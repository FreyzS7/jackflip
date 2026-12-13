// Independent measurement tool for jackflip. Reads only what Windows reports; shares no code
// with the app. Writes a report next to the exe.
//
//   probe.exe   current default output per role, jackflip process counters, 10 s idle CPU
//               cycles, Run / StartupApproved registry values          -> probe.txt
//   stress.exe  same counters, then N flips via jackflip's own remote-toggle message,
//               then counters again (an even N ends where it started)  -> stress.txt
//
// Build (MinGW):  x86_64-w64-mingw32-gcc -O2 -municode -mwindows -static -s probe.c -o probe.exe -lole32 -luuid -lpsapi
//                 ... -DSTRESS -o stress.exe
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <initguid.h>
#include <mmdeviceapi.h>
#include <functiondiscoverykeys_devpkey.h>
#include <psapi.h>
#include <tlhelp32.h>
#include <stdio.h>
#include <wchar.h>

#define WM_REMOTE_TOGGLE (WM_APP + 3)
#ifndef STRESS_FLIPS
#define STRESS_FLIPS 40
#endif

static FILE *out;

static void w(const wchar_t *fmt, ...) {
    wchar_t buf[2048];
    va_list ap;
    va_start(ap, fmt);
    _vsnwprintf(buf, 2047, fmt, ap);
    buf[2047] = 0;
    va_end(ap);
    char u8[8192];
    int n = WideCharToMultiByte(CP_UTF8, 0, buf, -1, u8, sizeof u8, NULL, NULL);
    if (n > 1) fwrite(u8, 1, n - 1, out);
    fflush(out);
}

static void defaults(void) {
    IMMDeviceEnumerator *en = NULL;
    if (FAILED(CoCreateInstance(&CLSID_MMDeviceEnumerator, NULL, CLSCTX_ALL, &IID_IMMDeviceEnumerator, (void **)&en))) {
        w(L"  enumerator unavailable\n");
        return;
    }
    const wchar_t *roles[3] = {L"Console", L"Multimedia", L"Communications"};
    for (int r = 0; r < 3; r++) {
        IMMDevice *d = NULL;
        if (FAILED(IMMDeviceEnumerator_GetDefaultAudioEndpoint(en, eRender, (ERole)r, &d))) {
            w(L"  %-14ls: (none)\n", roles[r]);
            continue;
        }
        IPropertyStore *ps = NULL;
        PROPVARIANT v;
        PropVariantInit(&v);
        const wchar_t *name = L"?";
        if (SUCCEEDED(IMMDevice_OpenPropertyStore(d, STGM_READ, &ps)) &&
            SUCCEEDED(IPropertyStore_GetValue(ps, &PKEY_Device_FriendlyName, &v)) && v.vt == VT_LPWSTR)
            name = v.pwszVal;
        w(L"  %-14ls: %ls\n", roles[r], name);
        PropVariantClear(&v);
        if (ps) IPropertyStore_Release(ps);
        IMMDevice_Release(d);
    }
    IMMDeviceEnumerator_Release(en);
}

static DWORD find_pid(void) {
    DWORD pid = 0;
    HANDLE snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
    PROCESSENTRY32W pe = {sizeof pe};
    if (snap == INVALID_HANDLE_VALUE) return 0;
    for (BOOL ok = Process32FirstW(snap, &pe); ok; ok = Process32NextW(snap, &pe))
        if (_wcsicmp(pe.szExeFile, L"jackflip.exe") == 0) { pid = pe.th32ProcessID; break; }
    CloseHandle(snap);
    return pid;
}

static int threads_of(DWORD pid) {
    int n = 0;
    HANDLE snap = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
    THREADENTRY32 te = {sizeof te};
    if (snap == INVALID_HANDLE_VALUE) return -1;
    for (BOOL ok = Thread32First(snap, &te); ok; ok = Thread32Next(snap, &te))
        if (te.th32OwnerProcessID == pid) n++;
    CloseHandle(snap);
    return n;
}

static void counters(const wchar_t *label) {
    DWORD pid = find_pid();
    if (!pid) { w(L"[%ls] jackflip.exe not running\n", label); return; }
    HANDLE p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pid);
    if (!p) { w(L"[%ls] OpenProcess failed %lu\n", label, GetLastError()); return; }
    PROCESS_MEMORY_COUNTERS_EX m = {sizeof m};
    GetProcessMemoryInfo(p, (PROCESS_MEMORY_COUNTERS *)&m, sizeof m);
    DWORD handles = 0;
    GetProcessHandleCount(p, &handles);
    FILETIME c, e, k, u;
    GetProcessTimes(p, &c, &e, &k, &u);
    ULONGLONG cpu100ns = (((ULONGLONG)k.dwHighDateTime << 32) | k.dwLowDateTime) +
                         (((ULONGLONG)u.dwHighDateTime << 32) | u.dwLowDateTime);
    w(L"[%ls] pid=%lu private=%.0f KB workingset=%.0f KB peakWS=%.0f KB handles=%lu gdi=%lu user=%lu threads=%d cpu=%.3f s\n",
      label, pid, m.PrivateUsage / 1024.0, m.WorkingSetSize / 1024.0, m.PeakWorkingSetSize / 1024.0, handles,
      GetGuiResources(p, GR_GDIOBJECTS), GetGuiResources(p, GR_USEROBJECTS), threads_of(pid), cpu100ns / 1e7);
    CloseHandle(p);
}

static void idle_cycles(DWORD ms) {
    DWORD pid = find_pid();
    HANDLE p = pid ? OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, FALSE, pid) : NULL;
    if (!p) return;
    ULONG64 a = 0, b = 0;
    QueryProcessCycleTime(p, &a);
    Sleep(ms);
    QueryProcessCycleTime(p, &b);
    w(L"idle %lu ms: %llu CPU cycles used by jackflip\n", ms, (unsigned long long)(b - a));
    CloseHandle(p);
}

static void registry(void) {
    wchar_t buf[1024];
    DWORD cb = sizeof buf;
    if (RegGetValueW(HKEY_CURRENT_USER, L"Software\\Microsoft\\Windows\\CurrentVersion\\Run", L"jackflip",
                     RRF_RT_REG_SZ, NULL, buf, &cb) == ERROR_SUCCESS)
        w(L"Run\\jackflip = %ls\n", buf);
    else
        w(L"Run\\jackflip = (missing)\n");
    BYTE bin[64];
    cb = sizeof bin;
    if (RegGetValueW(HKEY_CURRENT_USER, L"Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run",
                     L"jackflip", RRF_RT_REG_BINARY, NULL, bin, &cb) == ERROR_SUCCESS)
        w(L"StartupApproved\\Run\\jackflip first byte = 0x%02X (%ls)\n", bin[0], (bin[0] & 1) ? L"disabled" : L"enabled");
    else
        w(L"StartupApproved\\Run\\jackflip = (missing = enabled)\n");
}

int WINAPI wWinMain(HINSTANCE a, HINSTANCE b, PWSTR c, int d) {
    (void)a; (void)b; (void)c; (void)d;
    wchar_t path[MAX_PATH];
    GetModuleFileNameW(NULL, path, MAX_PATH);
    wchar_t *slash = wcsrchr(path, L'\\');
#ifdef STRESS
    if (slash) wcscpy(slash + 1, L"stress.txt");
#else
    if (slash) wcscpy(slash + 1, L"probe.txt");
#endif
    out = _wfopen(path, L"wb");
    if (!out) return 1;
    CoInitializeEx(NULL, COINIT_MULTITHREADED);
    SYSTEMTIME st;
    GetLocalTime(&st);
    w(L"%04d-%02d-%02d %02d:%02d:%02d\n", st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond);
    w(L"defaults:\n");
    defaults();
    counters(L"before");
#ifdef STRESS
    HWND h = FindWindowW(L"jackflip.tray", NULL);
    if (!h) { w(L"jackflip window not found\n"); }
    else {
        for (int i = 0; i < STRESS_FLIPS; i++) {
            PostMessageW(h, WM_REMOTE_TOGGLE, 0, 0);
            Sleep(150);
            if (i == 0) { w(L"after 1 flip:\n"); defaults(); }
        }
        Sleep(1500);
        w(L"after %d flips:\n", STRESS_FLIPS);
        defaults();
        counters(L"after");
    }
#else
    idle_cycles(10000);
    counters(L"after idle");
    registry();
#endif
    CoUninitialize();
    w(L"-- done --\n");
    fclose(out);
    return 0;
}
