// Read-only audio endpoint recon: every render/capture endpoint, state, form factor, jack
// info and default per role. Writes recon.txt next to the exe. Changes nothing.
// Build (MinGW): x86_64-w64-mingw32-gcc -O2 -municode -mwindows -static -s recon.c -o recon.exe -lole32 -luuid -loleaut32
#define COBJMACROS
#define INITGUID
#include <windows.h>
#include <initguid.h>
#include <mmdeviceapi.h>
#include <functiondiscoverykeys_devpkey.h>
#include <devicetopology.h>
#include <stdio.h>
#include <wchar.h>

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
}

static const wchar_t *state_name(DWORD s) {
    switch (s) {
    case DEVICE_STATE_ACTIVE: return L"ACTIVE";
    case DEVICE_STATE_DISABLED: return L"DISABLED";
    case DEVICE_STATE_NOTPRESENT: return L"NOTPRESENT";
    case DEVICE_STATE_UNPLUGGED: return L"UNPLUGGED";
    default: return L"?";
    }
}

static const wchar_t *ff_name(UINT v) {
    static const wchar_t *n[] = {L"RemoteNetworkDevice", L"Speakers", L"LineLevel", L"Headphones",
        L"Microphone", L"Headset", L"Handset", L"UnknownDigitalPassthrough", L"SPDIF",
        L"DigitalAudioDisplayDevice", L"UnknownFormFactor"};
    return v < 11 ? n[v] : L"?";
}

static const wchar_t *geo_name(int v) {
    static const wchar_t *n[] = {L"?", L"Rear", L"Front", L"Left", L"Right", L"Top", L"Bottom",
        L"RearPanel", L"Riser", L"InsideMobileLid", L"Drivebay", L"HDMI", L"OutsideMobileLid",
        L"ATAPI", L"NotApplicable", L"Reserved6"};
    return (v >= 0 && v < 16) ? n[v] : L"?";
}

static const wchar_t *conn_name(int v) {
    static const wchar_t *n[] = {L"Unknown", L"3.5mm", L"Quarter", L"AtapiInternal", L"RCA",
        L"Optical", L"OtherDigital", L"OtherAnalog", L"MultichannelAnalogDIN", L"XLR", L"RJ11",
        L"Combination"};
    return (v >= 0 && v < 12) ? n[v] : L"?";
}

static void prop_str(IPropertyStore *ps, const PROPERTYKEY *k, const wchar_t *label) {
    PROPVARIANT v;
    PropVariantInit(&v);
    if (SUCCEEDED(IPropertyStore_GetValue(ps, k, &v)) && v.vt == VT_LPWSTR)
        w(L"    %ls: %ls\n", label, v.pwszVal);
    PropVariantClear(&v);
}

static void jacks(IMMDevice *dev) {
    IDeviceTopology *dt = NULL;
    IConnector *cep = NULL, *cdev = NULL;
    IPart *part = NULL;
    IKsJackDescription *jd = NULL;
    IKsJackDescription2 *jd2 = NULL;
    HRESULT hr = IMMDevice_Activate(dev, &IID_IDeviceTopology, CLSCTX_ALL, NULL, (void **)&dt);
    if (SUCCEEDED(hr)) hr = IDeviceTopology_GetConnector(dt, 0, &cep);
    if (SUCCEEDED(hr)) hr = IConnector_GetConnectedTo(cep, &cdev);
    if (SUCCEEDED(hr)) hr = IConnector_QueryInterface(cdev, &IID_IPart, (void **)&part);
    if (SUCCEEDED(hr)) hr = IPart_Activate(part, CLSCTX_INPROC_SERVER, &IID_IKsJackDescription, (void **)&jd);
    if (FAILED(hr)) {
        w(L"    jacks: n/a (hr=0x%08lX)\n", (unsigned long)hr);
    } else {
        UINT n = 0;
        IKsJackDescription_GetJackCount(jd, &n);
        IPart_Activate(part, CLSCTX_INPROC_SERVER, &IID_IKsJackDescription2, (void **)&jd2);
        w(L"    jacks: %u\n", n);
        for (UINT i = 0; i < n; i++) {
            KSJACK_DESCRIPTION d;
            if (FAILED(IKsJackDescription_GetJackDescription(jd, i, &d))) continue;
            w(L"      [%u] conn=%ls geo=%ls gen=%d port=%d color=#%06lX connected=%d",
              i, conn_name(d.ConnectionType), geo_name(d.GeoLocation), (int)d.GenLocation,
              (int)d.PortConnection, (unsigned long)d.Color, (int)d.IsConnected);
            if (jd2) {
                KSJACK_DESCRIPTION2 d2;
                if (SUCCEEDED(IKsJackDescription2_GetJackDescription2(jd2, i, &d2)))
                    w(L" caps=0x%lX", (unsigned long)d2.JackCapabilities);
            }
            w(L"\n");
        }
    }
    if (jd2) IKsJackDescription2_Release(jd2);
    if (jd) IKsJackDescription_Release(jd);
    if (part) IPart_Release(part);
    if (cdev) IConnector_Release(cdev);
    if (cep) IConnector_Release(cep);
    if (dt) IDeviceTopology_Release(dt);
}

static void dump_flow(IMMDeviceEnumerator *en, EDataFlow flow, const wchar_t *title) {
    const wchar_t *roles[3] = {L"Console", L"Multimedia", L"Communications"};
    wchar_t *def[3] = {0};
    for (int r = 0; r < 3; r++) {
        IMMDevice *d = NULL;
        if (SUCCEEDED(IMMDeviceEnumerator_GetDefaultAudioEndpoint(en, flow, (ERole)r, &d))) {
            IMMDevice_GetId(d, &def[r]);
            IMMDevice_Release(d);
        }
    }
    w(L"\n== %ls ==\n", title);
    IMMDeviceCollection *col = NULL;
    if (FAILED(IMMDeviceEnumerator_EnumAudioEndpoints(en, flow, DEVICE_STATEMASK_ALL, &col))) {
        w(L"  enum failed\n");
        return;
    }
    UINT count = 0;
    IMMDeviceCollection_GetCount(col, &count);
    for (UINT i = 0; i < count; i++) {
        IMMDevice *d = NULL;
        if (FAILED(IMMDeviceCollection_Item(col, i, &d))) continue;
        LPWSTR id = NULL;
        DWORD st = 0;
        IMMDevice_GetId(d, &id);
        IMMDevice_GetState(d, &st);
        w(L"\n  #%u state=%ls\n    id: %ls\n", i, state_name(st), id ? id : L"?");
        wchar_t roleline[128] = L"";
        for (int r = 0; r < 3; r++)
            if (def[r] && id && wcscmp(def[r], id) == 0) {
                wcscat(roleline, L" ");
                wcscat(roleline, roles[r]);
            }
        if (roleline[0]) w(L"    DEFAULT FOR:%ls\n", roleline);
        IPropertyStore *ps = NULL;
        if (SUCCEEDED(IMMDevice_OpenPropertyStore(d, STGM_READ, &ps))) {
            prop_str(ps, &PKEY_Device_FriendlyName, L"name");
            prop_str(ps, &PKEY_Device_DeviceDesc, L"desc");
            prop_str(ps, &PKEY_DeviceInterface_FriendlyName, L"adapter");
            PROPVARIANT v;
            PropVariantInit(&v);
            if (SUCCEEDED(IPropertyStore_GetValue(ps, &PKEY_AudioEndpoint_FormFactor, &v)) && v.vt == VT_UI4)
                w(L"    formfactor: %ls\n", ff_name(v.ulVal));
            PropVariantClear(&v);
            PropVariantInit(&v);
            if (SUCCEEDED(IPropertyStore_GetValue(ps, &PKEY_AudioEndpoint_JackSubType, &v)) && v.vt == VT_LPWSTR)
                w(L"    jacksubtype: %ls\n", v.pwszVal);
            PropVariantClear(&v);
            IPropertyStore_Release(ps);
        }
        if (st == DEVICE_STATE_ACTIVE || st == DEVICE_STATE_UNPLUGGED) jacks(d);
        if (id) CoTaskMemFree(id);
        IMMDevice_Release(d);
    }
    IMMDeviceCollection_Release(col);
    for (int r = 0; r < 3; r++) if (def[r]) CoTaskMemFree(def[r]);
}

static void os_info(void) {
    HKEY k;
    if (RegOpenKeyExW(HKEY_LOCAL_MACHINE, L"SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion", 0, KEY_READ, &k)) return;
    const wchar_t *names[] = {L"ProductName", L"DisplayVersion", L"CurrentBuild", L"EditionID"};
    for (int i = 0; i < 4; i++) {
        wchar_t buf[256];
        DWORD sz = sizeof buf;
        if (!RegQueryValueExW(k, names[i], NULL, NULL, (LPBYTE)buf, &sz)) w(L"%ls: %ls\n", names[i], buf);
    }
    DWORD ubr = 0, sz = sizeof ubr;
    if (!RegQueryValueExW(k, L"UBR", NULL, NULL, (LPBYTE)&ubr, &sz)) w(L"UBR: %lu\n", (unsigned long)ubr);
    RegCloseKey(k);
}

int WINAPI wWinMain(HINSTANCE a, HINSTANCE b, PWSTR c, int d) {
    (void)a; (void)b; (void)c; (void)d;
    wchar_t path[MAX_PATH];
    GetModuleFileNameW(NULL, path, MAX_PATH);
    wchar_t *slash = wcsrchr(path, L'\\');
    if (slash) wcscpy(slash + 1, L"recon.txt");
    out = _wfopen(path, L"wb");
    if (!out) return 1;
    os_info();
    CoInitializeEx(NULL, COINIT_APARTMENTTHREADED);
    IMMDeviceEnumerator *en = NULL;
    HRESULT hr = CoCreateInstance(&CLSID_MMDeviceEnumerator, NULL, CLSCTX_ALL, &IID_IMMDeviceEnumerator, (void **)&en);
    if (FAILED(hr)) {
        w(L"CoCreateInstance failed 0x%08lX\n", (unsigned long)hr);
    } else {
        dump_flow(en, eRender, L"RENDER (output)");
        dump_flow(en, eCapture, L"CAPTURE (input)");
        IMMDeviceEnumerator_Release(en);
    }
    CoUninitialize();
    w(L"\n-- done --\n");
    fclose(out);
    return 0;
}
