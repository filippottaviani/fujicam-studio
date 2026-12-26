#ifdef _WIN32

#include <windows.h>
#include <dshow.h>
#include <olectl.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

// {8F4C7F92-4E3B-4A91-9D6B-2F1E8A30C5D1}
static const GUID CLSID_FujiCamVirtualCamera = {
    0x8f4c7f92, 0x4e3b, 0x4a91, {0x9d, 0x6b, 0x2f, 0x1e, 0x8a, 0x30, 0xc5, 0xd1}
};

static const wchar_t* kFriendlyName = L"FujiCam Virtual Camera";
static const wchar_t* kShmMappingName = L"Local\\FujiCamStudio_VideoShm_v1";

static volatile LONG g_dllRefCount = 0;

// Shared Memory Layout matching crates/fujicam-vcam/src/lib.rs
static const uint32_t SHM_MAGIC = 0x46554A49u; // "FUJI"
static const uint32_t SHM_VERSION = 1u;
static const size_t SHM_SLOT_BYTES = 1920ull * 1080ull * 2ull;
static const size_t SHM_NUM_SLOTS = 3ull;

struct SharedVideoHeader {
    uint32_t magic;
    uint32_t version;
    volatile LONG state;       // 0 = Standby, 1 = Streaming, 2 = Reconnecting
    volatile LONG write_index; // 0..2
    volatile LONGLONG frame_seq;
    volatile LONGLONG timestamp_100ns;
    volatile LONG width;
    volatile LONG height;
    volatile LONG fps_num;
    volatile LONG fps_den;
    volatile LONG pixel_format;
    uint32_t reserved[5];
};

static const size_t SHM_HEADER_BYTES = sizeof(SharedVideoHeader);
static const size_t SHM_TOTAL_BYTES = SHM_HEADER_BYTES + SHM_SLOT_BYTES * SHM_NUM_SLOTS;

// Minimal freestanding operator new/delete using Win32 process heap (avoids libstdc++ DLL dependency)
void* operator new(size_t size) noexcept {
    return HeapAlloc(GetProcessHeap(), HEAP_ZERO_MEMORY, size ? size : 1);
}
void operator delete(void* ptr) noexcept {
    if (ptr) HeapFree(GetProcessHeap(), 0, ptr);
}
void operator delete(void* ptr, size_t) noexcept {
    if (ptr) HeapFree(GetProcessHeap(), 0, ptr);
}

struct FormatEntry {
    int width;
    int height;
    bool is_yuy2; // true = YUY2 (16bpp), false = RGB32 (32bpp)
};

static const FormatEntry kSupportedFormats[4] = {
    {1920, 1080, true},
    {1920, 1080, false},
    {1280, 720, true},
    {1280, 720, false},
};

static void FreeMediaTypeFields(AM_MEDIA_TYPE& mt) {
    if (mt.cbFormat != 0 && mt.pbFormat != nullptr) {
        CoTaskMemFree(mt.pbFormat);
        mt.cbFormat = 0;
        mt.pbFormat = nullptr;
    }
    if (mt.pUnk != nullptr) {
        mt.pUnk->Release();
        mt.pUnk = nullptr;
    }
}

static HRESULT CopyMediaTypeFields(AM_MEDIA_TYPE* dst, const AM_MEDIA_TYPE* src) {
    if (!dst || !src) return E_POINTER;
    *dst = *src;
    dst->pUnk = nullptr;
    if (src->cbFormat > 0 && src->pbFormat != nullptr) {
        dst->pbFormat = static_cast<BYTE*>(CoTaskMemAlloc(src->cbFormat));
        if (!dst->pbFormat) return E_OUTOFMEMORY;
        memcpy(dst->pbFormat, src->pbFormat, src->cbFormat);
    } else {
        dst->cbFormat = 0;
        dst->pbFormat = nullptr;
    }
    return S_OK;
}

static HRESULT BuildMediaTypeForIndex(int index, AM_MEDIA_TYPE* pmt) {
    if (!pmt) return E_POINTER;
    if (index < 0 || index >= 4) return VFW_S_NO_MORE_ITEMS;

    memset(pmt, 0, sizeof(AM_MEDIA_TYPE));
    const FormatEntry& fmt = kSupportedFormats[index];

    VIDEOINFOHEADER* vih = static_cast<VIDEOINFOHEADER*>(CoTaskMemAlloc(sizeof(VIDEOINFOHEADER)));
    if (!vih) return E_OUTOFMEMORY;
    memset(vih, 0, sizeof(VIDEOINFOHEADER));

    const int bpp = fmt.is_yuy2 ? 16 : 32;
    const DWORD image_bytes = static_cast<DWORD>(fmt.width * fmt.height * (bpp / 8));

    vih->AvgTimePerFrame = 333333; // 30.00 FPS (100ns units)
    vih->dwBitRate = image_bytes * 8 * 30;
    vih->bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
    vih->bmiHeader.biWidth = fmt.width;
    vih->bmiHeader.biHeight = fmt.height;
    vih->bmiHeader.biPlanes = 1;
    vih->bmiHeader.biBitCount = static_cast<WORD>(bpp);
    vih->bmiHeader.biCompression = fmt.is_yuy2 ? 0x32595559u /* 'YUY2' */ : BI_RGB;
    vih->bmiHeader.biSizeImage = image_bytes;

    pmt->majortype = MEDIATYPE_Video;
    pmt->subtype = fmt.is_yuy2 ? MEDIASUBTYPE_YUY2 : MEDIASUBTYPE_RGB32;
    pmt->bFixedSizeSamples = TRUE;
    pmt->bTemporalCompression = FALSE;
    pmt->lSampleSize = image_bytes;
    pmt->formattype = FORMAT_VideoInfo;
    pmt->cbFormat = sizeof(VIDEOINFOHEADER);
    pmt->pbFormat = reinterpret_cast<BYTE*>(vih);
    return S_OK;
}

class FujiCamFilter;
class FujiCamPin;

// EnumMediaTypes COM helper
class FujiEnumMediaTypes : public IEnumMediaTypes {
    volatile LONG m_ref;
    int m_index;
public:
    explicit FujiEnumMediaTypes(int start = 0) : m_ref(1), m_index(start) {
        InterlockedIncrement(&g_dllRefCount);
    }
    virtual ~FujiEnumMediaTypes() {
        InterlockedDecrement(&g_dllRefCount);
    }

    STDMETHODIMP QueryInterface(REFIID riid, void** ppv) override {
        if (!ppv) return E_POINTER;
        if (riid == IID_IUnknown || riid == IID_IEnumMediaTypes) {
            *ppv = static_cast<IEnumMediaTypes*>(this);
            AddRef();
            return S_OK;
        }
        *ppv = nullptr;
        return E_NOINTERFACE;
    }
    STDMETHODIMP_(ULONG) AddRef() override { return InterlockedIncrement(&m_ref); }
    STDMETHODIMP_(ULONG) Release() override {
        ULONG r = InterlockedDecrement(&m_ref);
        if (r == 0) delete this;
        return r;
    }
    STDMETHODIMP Next(ULONG cMediaTypes, AM_MEDIA_TYPE** ppMediaTypes, ULONG* pcFetched) override {
        if (!ppMediaTypes) return E_POINTER;
        if (cMediaTypes > 1 && !pcFetched) return E_INVALIDARG;
        ULONG fetched = 0;
        while (fetched < cMediaTypes && m_index < 4) {
            AM_MEDIA_TYPE* pmt = static_cast<AM_MEDIA_TYPE*>(CoTaskMemAlloc(sizeof(AM_MEDIA_TYPE)));
            if (!pmt) return E_OUTOFMEMORY;
            if (FAILED(BuildMediaTypeForIndex(m_index, pmt))) {
                CoTaskMemFree(pmt);
                break;
            }
            ppMediaTypes[fetched++] = pmt;
            m_index++;
        }
        if (pcFetched) *pcFetched = fetched;
        return (fetched == cMediaTypes) ? S_OK : S_FALSE;
    }
    STDMETHODIMP Skip(ULONG cMediaTypes) override {
        m_index += static_cast<int>(cMediaTypes);
        return (m_index <= 4) ? S_OK : S_FALSE;
    }
    STDMETHODIMP Reset() override {
        m_index = 0;
        return S_OK;
    }
    STDMETHODIMP Clone(IEnumMediaTypes** ppEnum) override {
        if (!ppEnum) return E_POINTER;
        *ppEnum = new FujiEnumMediaTypes(m_index);
        return *ppEnum ? S_OK : E_OUTOFMEMORY;
    }
};

// YUY2 pixel -> BGRA helper
static inline void YuvToBgr(int y, int u, int v, BYTE& b, BYTE& g, BYTE& r) {
    int c = y - 16;
    int d = u - 128;
    int e = v - 128;
    int rr = (298 * c + 409 * e + 128) >> 8;
    int gg = (298 * c - 100 * d - 208 * e + 128) >> 8;
    int bb = (298 * c + 516 * d + 128) >> 8;
    r = static_cast<BYTE>(rr < 0 ? 0 : (rr > 255 ? 255 : rr));
    g = static_cast<BYTE>(gg < 0 ? 0 : (gg > 255 ? 255 : gg));
    b = static_cast<BYTE>(bb < 0 ? 0 : (bb > 255 ? 255 : bb));
}

// Draws clean dark studio Standby/Reconnecting frame when FujiCam Studio is idle or camera unplugged
static void FillStandbyFrame(BYTE* dst, int dst_w, int dst_h, bool is_yuy2, uint64_t tick, bool reconnecting) {
    const int bar_pos = static_cast<int>((tick * 12) % static_cast<uint64_t>(dst_w));
    if (is_yuy2) {
        for (int y = 0; y < dst_h; ++y) {
            BYTE* row = dst + static_cast<size_t>(y) * static_cast<size_t>(dst_w) * 2;
            const bool in_box = (y >= dst_h / 2 - 48 && y <= dst_h / 2 + 48);
            const bool in_bar = (y >= dst_h / 2 + 64 && y <= dst_h / 2 + 72);
            for (int x = 0; x < dst_w; x += 2) {
                BYTE Y = 24, U = 128, V = 128;
                if (in_box && x >= dst_w / 2 - 84 && x <= dst_w / 2 + 84) {
                    // Subtle Fujifilm camera body silhouette + lens circle
                    int dx = x - dst_w / 2;
                    int dy = y - dst_h / 2;
                    int r2 = dx * dx + dy * dy;
                    if (r2 >= 26 * 26 && r2 <= 34 * 34) {
                        // Accent ring: emerald green if standby, warm amber if reconnecting
                        Y = reconnecting ? 162 : 138;
                        U = reconnecting ? 72 : 112;
                        V = reconnecting ? 176 : 104;
                    } else {
                        Y = 38;
                    }
                } else if (in_bar && x >= bar_pos && x < bar_pos + 160) {
                    Y = 156;
                    U = 90;
                    V = 168;
                }
                row[x * 2 + 0] = Y;
                row[x * 2 + 1] = U;
                row[x * 2 + 2] = Y;
                row[x * 2 + 3] = V;
            }
        }
    } else {
        for (int y = 0; y < dst_h; ++y) {
            // Bottom-up DIB row index
            int src_y = (dst_h - 1) - y;
            BYTE* row = dst + static_cast<size_t>(y) * static_cast<size_t>(dst_w) * 4;
            const bool in_bar = (src_y >= dst_h / 2 + 64 && src_y <= dst_h / 2 + 72);
            for (int x = 0; x < dst_w; ++x) {
                BYTE b = 22, g = 20, r = 19;
                int dx = x - dst_w / 2;
                int dy = src_y - dst_h / 2;
                int r2 = dx * dx + dy * dy;
                if (r2 >= 26 * 26 && r2 <= 34 * 34) {
                    r = reconnecting ? 235 : 72;
                    g = reconnecting ? 155 : 196;
                    b = reconnecting ? 48 : 138;
                } else if (in_bar && x >= bar_pos && x < bar_pos + 160) {
                    r = 225; g = 98; b = 52;
                }
                row[x * 4 + 0] = b;
                row[x * 4 + 1] = g;
                row[x * 4 + 2] = r;
                row[x * 4 + 3] = 255;
            }
        }
    }
}

class FujiCamPin : public IPin, public IAMStreamConfig, public IKsPropertySet {
public:
    FujiCamFilter* m_parent;
    IPin* m_connectedPin;
    IMemInputPin* m_memInput;
    IMemAllocator* m_allocator;
    AM_MEDIA_TYPE m_mt;
    int m_preferredIndex;
    HANDLE m_workerThread;
    HANDLE m_stopEvent;

    explicit FujiCamPin(FujiCamFilter* parent);
    virtual ~FujiCamPin();

    HRESULT StartStreamingThread();
    void StopStreamingThread();
    static DWORD WINAPI ThreadEntry(LPVOID param);
    void StreamingLoop();

    // IUnknown (delegated to parent filter lifetime + DLL ref)
    STDMETHODIMP QueryInterface(REFIID riid, void** ppv) override;
    STDMETHODIMP_(ULONG) AddRef() override;
    STDMETHODIMP_(ULONG) Release() override;

    // IPin
    STDMETHODIMP Connect(IPin* pReceivePin, const AM_MEDIA_TYPE* pmt) override;
    STDMETHODIMP ReceiveConnection(IPin* pConnector, const AM_MEDIA_TYPE* pmt) override;
    STDMETHODIMP Disconnect() override;
    STDMETHODIMP ConnectedTo(IPin** pPin) override;
    STDMETHODIMP ConnectionMediaType(AM_MEDIA_TYPE* pmt) override;
    STDMETHODIMP QueryPinInfo(PIN_INFO* pInfo) override;
    STDMETHODIMP QueryDirection(PIN_DIRECTION* pPinDir) override;
    STDMETHODIMP QueryId(LPWSTR* Id) override;
    STDMETHODIMP QueryAccept(const AM_MEDIA_TYPE* pmt) override;
    STDMETHODIMP EnumMediaTypes(IEnumMediaTypes** ppEnum) override;
    STDMETHODIMP QueryInternalConnections(IPin** apPin, ULONG* nPin) override;
    STDMETHODIMP EndOfStream() override { return S_OK; }
    STDMETHODIMP BeginFlush() override { return S_OK; }
    STDMETHODIMP EndFlush() override { return S_OK; }
    STDMETHODIMP NewSegment(REFERENCE_TIME, REFERENCE_TIME, double) override { return S_OK; }

    // IAMStreamConfig
    STDMETHODIMP SetFormat(AM_MEDIA_TYPE* pmt) override;
    STDMETHODIMP GetFormat(AM_MEDIA_TYPE** ppmt) override;
    STDMETHODIMP GetNumberOfCapabilities(int* piCount, int* piSize) override;
    STDMETHODIMP GetStreamCaps(int iIndex, AM_MEDIA_TYPE** ppmt, BYTE* pSCC) override;

    // IKsPropertySet
    STDMETHODIMP Set(REFGUID, DWORD, LPVOID, DWORD, LPVOID, DWORD) override { return E_NOTIMPL; }
    STDMETHODIMP Get(REFGUID guidPropSet, DWORD dwPropID, LPVOID, DWORD, LPVOID pPropData, DWORD cbPropData, DWORD* pcbReturned) override;
    STDMETHODIMP QuerySupported(REFGUID guidPropSet, DWORD dwPropID, DWORD* pTypeSupport) override;
};

class FujiCamFilter : public IBaseFilter, public IAMFilterMiscFlags {
public:
    volatile LONG m_ref;
    CRITICAL_SECTION m_lock;
    FILTER_STATE m_state;
    IFilterGraph* m_graph;
    IReferenceClock* m_clock;
    FujiCamPin* m_pin;

    FujiCamFilter() : m_ref(1), m_state(State_Stopped), m_graph(nullptr), m_clock(nullptr) {
        InterlockedIncrement(&g_dllRefCount);
        InitializeCriticalSection(&m_lock);
        m_pin = new FujiCamPin(this);
    }

    virtual ~FujiCamFilter() {
        if (m_pin) {
            m_pin->StopStreamingThread();
            delete m_pin;
            m_pin = nullptr;
        }
        if (m_clock) m_clock->Release();
        DeleteCriticalSection(&m_lock);
        InterlockedDecrement(&g_dllRefCount);
    }

    STDMETHODIMP QueryInterface(REFIID riid, void** ppv) override {
        if (!ppv) return E_POINTER;
        if (riid == IID_IUnknown || riid == IID_IPersist || riid == IID_IMediaFilter || riid == IID_IBaseFilter) {
            *ppv = static_cast<IBaseFilter*>(this);
            AddRef();
            return S_OK;
        }
        if (riid == IID_IAMFilterMiscFlags) {
            *ppv = static_cast<IAMFilterMiscFlags*>(this);
            AddRef();
            return S_OK;
        }
        *ppv = nullptr;
        return E_NOINTERFACE;
    }
    STDMETHODIMP_(ULONG) AddRef() override { return InterlockedIncrement(&m_ref); }
    STDMETHODIMP_(ULONG) Release() override {
        ULONG r = InterlockedDecrement(&m_ref);
        if (r == 0) delete this;
        return r;
    }

    // IPersist
    STDMETHODIMP GetClassID(CLSID* pClsID) override {
        if (!pClsID) return E_POINTER;
        *pClsID = CLSID_FujiCamVirtualCamera;
        return S_OK;
    }

    // IMediaFilter
    STDMETHODIMP Stop() override {
        EnterCriticalSection(&m_lock);
        m_state = State_Stopped;
        m_pin->StopStreamingThread();
        if (m_pin->m_allocator) m_pin->m_allocator->Decommit();
        LeaveCriticalSection(&m_lock);
        return S_OK;
    }
    STDMETHODIMP Pause() override {
        EnterCriticalSection(&m_lock);
        if (m_state == State_Stopped && m_pin->m_connectedPin && m_pin->m_allocator) {
            m_pin->m_allocator->Commit();
            m_pin->StartStreamingThread();
        }
        m_state = State_Paused;
        LeaveCriticalSection(&m_lock);
        return S_OK;
    }
    STDMETHODIMP Run(REFERENCE_TIME) override {
        EnterCriticalSection(&m_lock);
        if (m_state == State_Stopped && m_pin->m_connectedPin && m_pin->m_allocator) {
            m_pin->m_allocator->Commit();
        }
        m_state = State_Running;
        if (m_pin->m_connectedPin) {
            m_pin->StartStreamingThread();
        }
        LeaveCriticalSection(&m_lock);
        return S_OK;
    }
    STDMETHODIMP GetState(DWORD, FILTER_STATE* State) override {
        if (!State) return E_POINTER;
        *State = m_state;
        return (m_state == State_Paused) ? VFW_S_CANT_CUE : S_OK;
    }
    STDMETHODIMP SetSyncSource(IReferenceClock* pClock) override {
        EnterCriticalSection(&m_lock);
        if (m_clock) m_clock->Release();
        m_clock = pClock;
        if (m_clock) m_clock->AddRef();
        LeaveCriticalSection(&m_lock);
        return S_OK;
    }
    STDMETHODIMP GetSyncSource(IReferenceClock** pClock) override {
        if (!pClock) return E_POINTER;
        EnterCriticalSection(&m_lock);
        *pClock = m_clock;
        if (m_clock) m_clock->AddRef();
        LeaveCriticalSection(&m_lock);
        return S_OK;
    }

    // IBaseFilter
    STDMETHODIMP EnumPins(IEnumPins** ppEnum) override;
    STDMETHODIMP FindPin(LPCWSTR Id, IPin** ppPin) override {
        if (!ppPin || !Id) return E_POINTER;
        if (wcscmp(Id, L"Capture") == 0) {
            *ppPin = static_cast<IPin*>(m_pin);
            m_pin->AddRef();
            return S_OK;
        }
        *ppPin = nullptr;
        return VFW_E_NOT_FOUND;
    }
    STDMETHODIMP QueryFilterInfo(FILTER_INFO* pInfo) override {
        if (!pInfo) return E_POINTER;
        wcsncpy(pInfo->achName, kFriendlyName, MAX_FILTER_NAME - 1);
        pInfo->achName[MAX_FILTER_NAME - 1] = L'\0';
        pInfo->pGraph = m_graph;
        if (m_graph) m_graph->AddRef();
        return S_OK;
    }
    STDMETHODIMP JoinFilterGraph(IFilterGraph* pGraph, LPCWSTR) override {
        EnterCriticalSection(&m_lock);
        m_graph = pGraph;
        LeaveCriticalSection(&m_lock);
        return S_OK;
    }
    STDMETHODIMP QueryVendorInfo(LPWSTR* pVendorInfo) override {
        if (!pVendorInfo) return E_POINTER;
        const wchar_t* v = L"FujiCam Studio Open Source";
        size_t bytes = (wcslen(v) + 1) * sizeof(wchar_t);
        *pVendorInfo = static_cast<LPWSTR>(CoTaskMemAlloc(bytes));
        if (!*pVendorInfo) return E_OUTOFMEMORY;
        memcpy(*pVendorInfo, v, bytes);
        return S_OK;
    }

    // IAMFilterMiscFlags
    STDMETHODIMP_(ULONG) GetMiscFlags() override {
        return AM_FILTER_MISC_FLAGS_IS_SOURCE;
    }
};

class FujiEnumPins : public IEnumPins {
    volatile LONG m_ref;
    FujiCamFilter* m_filter;
    int m_pos;
public:
    FujiEnumPins(FujiCamFilter* f, int pos = 0) : m_ref(1), m_filter(f), m_pos(pos) {
        m_filter->AddRef();
    }
    virtual ~FujiEnumPins() {
        m_filter->Release();
    }
    STDMETHODIMP QueryInterface(REFIID riid, void** ppv) override {
        if (!ppv) return E_POINTER;
        if (riid == IID_IUnknown || riid == IID_IEnumPins) {
            *ppv = static_cast<IEnumPins*>(this);
            AddRef();
            return S_OK;
        }
        *ppv = nullptr;
        return E_NOINTERFACE;
    }
    STDMETHODIMP_(ULONG) AddRef() override { return InterlockedIncrement(&m_ref); }
    STDMETHODIMP_(ULONG) Release() override {
        ULONG r = InterlockedDecrement(&m_ref);
        if (r == 0) delete this;
        return r;
    }
    STDMETHODIMP Next(ULONG cPins, IPin** ppPins, ULONG* pcFetched) override {
        if (!ppPins) return E_POINTER;
        if (cPins > 1 && !pcFetched) return E_INVALIDARG;
        ULONG fetched = 0;
        if (m_pos == 0 && cPins >= 1) {
            ppPins[0] = static_cast<IPin*>(m_filter->m_pin);
            m_filter->m_pin->AddRef();
            m_pos = 1;
            fetched = 1;
        }
        if (pcFetched) *pcFetched = fetched;
        return (fetched == cPins) ? S_OK : S_FALSE;
    }
    STDMETHODIMP Skip(ULONG cPins) override {
        m_pos += static_cast<int>(cPins);
        return (m_pos <= 1) ? S_OK : S_FALSE;
    }
    STDMETHODIMP Reset() override {
        m_pos = 0;
        return S_OK;
    }
    STDMETHODIMP Clone(IEnumPins** ppEnum) override {
        if (!ppEnum) return E_POINTER;
        *ppEnum = new FujiEnumPins(m_filter, m_pos);
        return *ppEnum ? S_OK : E_OUTOFMEMORY;
    }
};

STDMETHODIMP FujiCamFilter::EnumPins(IEnumPins** ppEnum) {
    if (!ppEnum) return E_POINTER;
    *ppEnum = new FujiEnumPins(this, 0);
    return *ppEnum ? S_OK : E_OUTOFMEMORY;
}

// FujiCamPin methods
FujiCamPin::FujiCamPin(FujiCamFilter* parent)
    : m_parent(parent),
      m_connectedPin(nullptr),
      m_memInput(nullptr),
      m_allocator(nullptr),
      m_preferredIndex(0),
      m_workerThread(nullptr),
      m_stopEvent(CreateEventW(nullptr, TRUE, FALSE, nullptr)) {
    memset(&m_mt, 0, sizeof(m_mt));
    BuildMediaTypeForIndex(0, &m_mt);
}

FujiCamPin::~FujiCamPin() {
    StopStreamingThread();
    if (m_connectedPin) m_connectedPin->Release();
    if (m_memInput) m_memInput->Release();
    if (m_allocator) m_allocator->Release();
    if (m_stopEvent) CloseHandle(m_stopEvent);
    FreeMediaTypeFields(m_mt);
}

STDMETHODIMP FujiCamPin::QueryInterface(REFIID riid, void** ppv) {
    if (!ppv) return E_POINTER;
    if (riid == IID_IUnknown || riid == IID_IPin) {
        *ppv = static_cast<IPin*>(this);
        AddRef();
        return S_OK;
    }
    if (riid == IID_IAMStreamConfig) {
        *ppv = static_cast<IAMStreamConfig*>(this);
        AddRef();
        return S_OK;
    }
    if (riid == IID_IKsPropertySet) {
        *ppv = static_cast<IKsPropertySet*>(this);
        AddRef();
        return S_OK;
    }
    *ppv = nullptr;
    return E_NOINTERFACE;
}

STDMETHODIMP_(ULONG) FujiCamPin::AddRef() { return m_parent->AddRef(); }
STDMETHODIMP_(ULONG) FujiCamPin::Release() { return m_parent->Release(); }

STDMETHODIMP FujiCamPin::QueryAccept(const AM_MEDIA_TYPE* pmt) {
    if (!pmt || pmt->majortype != MEDIATYPE_Video || pmt->formattype != FORMAT_VideoInfo) return S_FALSE;
    if (!pmt->pbFormat || pmt->cbFormat < sizeof(VIDEOINFOHEADER)) return S_FALSE;
    const VIDEOINFOHEADER* vih = reinterpret_cast<const VIDEOINFOHEADER*>(pmt->pbFormat);
    const int w = vih->bmiHeader.biWidth;
    const int h = abs(vih->bmiHeader.biHeight);
    const bool ok_res = (w == 1920 && h == 1080) || (w == 1280 && h == 720);
    const bool ok_sub = (pmt->subtype == MEDIASUBTYPE_YUY2 || pmt->subtype == MEDIASUBTYPE_RGB32);
    return (ok_res && ok_sub) ? S_OK : S_FALSE;
}

STDMETHODIMP FujiCamPin::Connect(IPin* pReceivePin, const AM_MEDIA_TYPE* pmt) {
    if (!pReceivePin) return E_POINTER;
    EnterCriticalSection(&m_parent->m_lock);
    if (m_connectedPin) {
        LeaveCriticalSection(&m_parent->m_lock);
        return VFW_E_ALREADY_CONNECTED;
    }

    if (pmt && pmt->majortype != GUID_NULL && pmt->subtype != GUID_NULL && pmt->formattype != GUID_NULL) {
        if (QueryAccept(pmt) != S_OK) {
            LeaveCriticalSection(&m_parent->m_lock);
            return VFW_E_TYPE_NOT_ACCEPTED;
        }
    }

    IMemInputPin* memIn = nullptr;
    if (FAILED(pReceivePin->QueryInterface(IID_IMemInputPin, reinterpret_cast<void**>(&memIn)))) {
        LeaveCriticalSection(&m_parent->m_lock);
        return VFW_E_NO_TRANSPORT;
    }

    // Try preferred format first, then fallback through our 4 supported formats
    int order[5] = {m_preferredIndex, 0, 1, 2, 3};
    bool negotiated = false;
    for (int k = 0; k < 5; ++k) {
        AM_MEDIA_TYPE candidate;
        if (FAILED(BuildMediaTypeForIndex(order[k], &candidate))) continue;
        if (pmt && pmt->subtype != GUID_NULL && pmt->subtype != candidate.subtype) {
            FreeMediaTypeFields(candidate);
            continue;
        }
        if (SUCCEEDED(pReceivePin->ReceiveConnection(static_cast<IPin*>(this), &candidate))) {
            FreeMediaTypeFields(m_mt);
            CopyMediaTypeFields(&m_mt, &candidate);
            FreeMediaTypeFields(candidate);
            negotiated = true;
            break;
        }
        FreeMediaTypeFields(candidate);
    }

    if (!negotiated) {
        memIn->Release();
        LeaveCriticalSection(&m_parent->m_lock);
        return VFW_E_NO_ACCEPTABLE_TYPES;
    }

    IMemAllocator* alloc = nullptr;
    if (FAILED(memIn->GetAllocator(&alloc)) || !alloc) {
        if (FAILED(CoCreateInstance(CLSID_MemoryAllocator, nullptr, CLSCTX_INPROC_SERVER, IID_IMemAllocator, reinterpret_cast<void**>(&alloc)))) {
            pReceivePin->Disconnect();
            memIn->Release();
            LeaveCriticalSection(&m_parent->m_lock);
            return VFW_E_NO_ALLOCATOR;
        }
    }

    ALLOCATOR_PROPERTIES req = {};
    ALLOCATOR_PROPERTIES actual = {};
    req.cBuffers = 4;
    req.cbBuffer = static_cast<long>(m_mt.lSampleSize);
    req.cbAlign = 16;
    req.cbPrefix = 0;

    if (FAILED(alloc->SetProperties(&req, &actual)) || FAILED(memIn->NotifyAllocator(alloc, FALSE))) {
        alloc->Release();
        pReceivePin->Disconnect();
        memIn->Release();
        LeaveCriticalSection(&m_parent->m_lock);
        return VFW_E_NO_ALLOCATOR;
    }

    m_connectedPin = pReceivePin;
    m_connectedPin->AddRef();
    m_memInput = memIn;
    m_allocator = alloc;
    LeaveCriticalSection(&m_parent->m_lock);
    return S_OK;
}

STDMETHODIMP FujiCamPin::ReceiveConnection(IPin*, const AM_MEDIA_TYPE*) {
    return E_UNEXPECTED; // Output pin only
}

STDMETHODIMP FujiCamPin::Disconnect() {
    EnterCriticalSection(&m_parent->m_lock);
    StopStreamingThread();
    if (m_allocator) {
        m_allocator->Decommit();
        m_allocator->Release();
        m_allocator = nullptr;
    }
    if (m_memInput) {
        m_memInput->Release();
        m_memInput = nullptr;
    }
    if (m_connectedPin) {
        m_connectedPin->Release();
        m_connectedPin = nullptr;
    }
    LeaveCriticalSection(&m_parent->m_lock);
    return S_OK;
}

STDMETHODIMP FujiCamPin::ConnectedTo(IPin** pPin) {
    if (!pPin) return E_POINTER;
    EnterCriticalSection(&m_parent->m_lock);
    *pPin = m_connectedPin;
    if (m_connectedPin) m_connectedPin->AddRef();
    HRESULT hr = m_connectedPin ? S_OK : VFW_E_NOT_CONNECTED;
    LeaveCriticalSection(&m_parent->m_lock);
    return hr;
}

STDMETHODIMP FujiCamPin::ConnectionMediaType(AM_MEDIA_TYPE* pmt) {
    if (!pmt) return E_POINTER;
    EnterCriticalSection(&m_parent->m_lock);
    if (!m_connectedPin) {
        LeaveCriticalSection(&m_parent->m_lock);
        return VFW_E_NOT_CONNECTED;
    }
    HRESULT hr = CopyMediaTypeFields(pmt, &m_mt);
    LeaveCriticalSection(&m_parent->m_lock);
    return hr;
}

STDMETHODIMP FujiCamPin::QueryPinInfo(PIN_INFO* pInfo) {
    if (!pInfo) return E_POINTER;
    pInfo->pFilter = static_cast<IBaseFilter*>(m_parent);
    m_parent->AddRef();
    pInfo->dir = PINDIR_OUTPUT;
    wcscpy(pInfo->achName, L"Capture");
    return S_OK;
}

STDMETHODIMP FujiCamPin::QueryDirection(PIN_DIRECTION* pPinDir) {
    if (!pPinDir) return E_POINTER;
    *pPinDir = PINDIR_OUTPUT;
    return S_OK;
}

STDMETHODIMP FujiCamPin::QueryId(LPWSTR* Id) {
    if (!Id) return E_POINTER;
    const wchar_t* name = L"Capture";
    size_t sz = (wcslen(name) + 1) * sizeof(wchar_t);
    *Id = static_cast<LPWSTR>(CoTaskMemAlloc(sz));
    if (!*Id) return E_OUTOFMEMORY;
    memcpy(*Id, name, sz);
    return S_OK;
}

STDMETHODIMP FujiCamPin::EnumMediaTypes(IEnumMediaTypes** ppEnum) {
    if (!ppEnum) return E_POINTER;
    *ppEnum = new FujiEnumMediaTypes(0);
    return *ppEnum ? S_OK : E_OUTOFMEMORY;
}

STDMETHODIMP FujiCamPin::QueryInternalConnections(IPin**, ULONG* nPin) {
    if (nPin) *nPin = 0;
    return E_NOTIMPL;
}

// IAMStreamConfig
STDMETHODIMP FujiCamPin::SetFormat(AM_MEDIA_TYPE* pmt) {
    if (!pmt) return E_POINTER;
    if (QueryAccept(pmt) != S_OK) return VFW_E_INVALIDMEDIATYPE;
    EnterCriticalSection(&m_parent->m_lock);
    FreeMediaTypeFields(m_mt);
    CopyMediaTypeFields(&m_mt, pmt);
    const VIDEOINFOHEADER* vih = reinterpret_cast<const VIDEOINFOHEADER*>(pmt->pbFormat);
    bool yuy2 = (pmt->subtype == MEDIASUBTYPE_YUY2);
    if (vih->bmiHeader.biWidth == 1920) m_preferredIndex = yuy2 ? 0 : 1;
    else m_preferredIndex = yuy2 ? 2 : 3;
    LeaveCriticalSection(&m_parent->m_lock);
    return S_OK;
}

STDMETHODIMP FujiCamPin::GetFormat(AM_MEDIA_TYPE** ppmt) {
    if (!ppmt) return E_POINTER;
    *ppmt = static_cast<AM_MEDIA_TYPE*>(CoTaskMemAlloc(sizeof(AM_MEDIA_TYPE)));
    if (!*ppmt) return E_OUTOFMEMORY;
    EnterCriticalSection(&m_parent->m_lock);
    HRESULT hr = CopyMediaTypeFields(*ppmt, &m_mt);
    LeaveCriticalSection(&m_parent->m_lock);
    return hr;
}

STDMETHODIMP FujiCamPin::GetNumberOfCapabilities(int* piCount, int* piSize) {
    if (!piCount || !piSize) return E_POINTER;
    *piCount = 4;
    *piSize = sizeof(VIDEO_STREAM_CONFIG_CAPS);
    return S_OK;
}

STDMETHODIMP FujiCamPin::GetStreamCaps(int iIndex, AM_MEDIA_TYPE** ppmt, BYTE* pSCC) {
    if (!ppmt || !pSCC) return E_POINTER;
    if (iIndex < 0 || iIndex >= 4) return S_FALSE;

    *ppmt = static_cast<AM_MEDIA_TYPE*>(CoTaskMemAlloc(sizeof(AM_MEDIA_TYPE)));
    if (!*ppmt) return E_OUTOFMEMORY;
    HRESULT hr = BuildMediaTypeForIndex(iIndex, *ppmt);
    if (FAILED(hr)) {
        CoTaskMemFree(*ppmt);
        *ppmt = nullptr;
        return hr;
    }

    const FormatEntry& fmt = kSupportedFormats[iIndex];
    VIDEO_STREAM_CONFIG_CAPS* caps = reinterpret_cast<VIDEO_STREAM_CONFIG_CAPS*>(pSCC);
    memset(caps, 0, sizeof(VIDEO_STREAM_CONFIG_CAPS));
    caps->guid = FORMAT_VideoInfo;
    caps->InputSize.cx = fmt.width;
    caps->InputSize.cy = fmt.height;
    caps->MinCroppingSize = caps->InputSize;
    caps->MaxCroppingSize = caps->InputSize;
    caps->CropGranularityX = 1;
    caps->CropGranularityY = 1;
    caps->MinOutputSize = caps->InputSize;
    caps->MaxOutputSize = caps->InputSize;
    caps->OutputGranularityX = 1;
    caps->OutputGranularityY = 1;
    caps->MinFrameInterval = 166666;  // up to 60 fps
    caps->MaxFrameInterval = 1000000; // down to 10 fps
    caps->MinBitsPerSecond = fmt.width * fmt.height * 16 * 10;
    caps->MaxBitsPerSecond = fmt.width * fmt.height * 32 * 60;
    return S_OK;
}

// IKsPropertySet (required by Chrome / WebRTC / Windows Media Foundation bridge)
STDMETHODIMP FujiCamPin::Get(REFGUID guidPropSet, DWORD dwPropID, LPVOID, DWORD, LPVOID pPropData, DWORD cbPropData, DWORD* pcbReturned) {
    if (guidPropSet != AMPROPSETID_Pin) return E_PROP_SET_UNSUPPORTED;
    if (dwPropID != AMPROPERTY_PIN_CATEGORY) return E_PROP_ID_UNSUPPORTED;
    if (!pPropData && pcbReturned) {
        *pcbReturned = sizeof(GUID);
        return S_OK;
    }
    if (!pPropData || cbPropData < sizeof(GUID)) return E_UNEXPECTED;
    *reinterpret_cast<GUID*>(pPropData) = PIN_CATEGORY_CAPTURE;
    if (pcbReturned) *pcbReturned = sizeof(GUID);
    return S_OK;
}

STDMETHODIMP FujiCamPin::QuerySupported(REFGUID guidPropSet, DWORD dwPropID, DWORD* pTypeSupport) {
    if (guidPropSet != AMPROPSETID_Pin) return E_PROP_SET_UNSUPPORTED;
    if (dwPropID != AMPROPERTY_PIN_CATEGORY) return E_PROP_ID_UNSUPPORTED;
    if (pTypeSupport) *pTypeSupport = KSPROPERTY_SUPPORT_GET;
    return S_OK;
}

HRESULT FujiCamPin::StartStreamingThread() {
    if (m_workerThread) return S_OK;
    ResetEvent(m_stopEvent);
    m_workerThread = CreateThread(nullptr, 0, ThreadEntry, this, 0, nullptr);
    return m_workerThread ? S_OK : E_FAIL;
}

void FujiCamPin::StopStreamingThread() {
    if (!m_workerThread) return;
    SetEvent(m_stopEvent);
    WaitForSingleObject(m_workerThread, 1500);
    CloseHandle(m_workerThread);
    m_workerThread = nullptr;
}

DWORD WINAPI FujiCamPin::ThreadEntry(LPVOID param) {
    static_cast<FujiCamPin*>(param)->StreamingLoop();
    return 0;
}

void FujiCamPin::StreamingLoop() {
    const VIDEOINFOHEADER* vih = reinterpret_cast<const VIDEOINFOHEADER*>(m_mt.pbFormat);
    const int dst_w = vih ? vih->bmiHeader.biWidth : 1920;
    const int dst_h = vih ? abs(vih->bmiHeader.biHeight) : 1080;
    const bool dst_yuy2 = (m_mt.subtype == MEDIASUBTYPE_YUY2);
    const REFERENCE_TIME frame_interval = (vih && vih->AvgTimePerFrame > 0) ? vih->AvgTimePerFrame : 333333;

    HANDLE hMap = nullptr;
    const uint8_t* shmBase = nullptr;

    REFERENCE_TIME rtStart = 0;
    uint64_t tick = 0;
    DWORD lastTickMs = GetTickCount();

    while (WaitForSingleObject(m_stopEvent, 0) != WAIT_OBJECT_0) {
        if (!shmBase) {
            hMap = OpenFileMappingW(FILE_MAP_READ, FALSE, kShmMappingName);
            if (hMap) {
                shmBase = static_cast<const uint8_t*>(MapViewOfFile(hMap, FILE_MAP_READ, 0, 0, SHM_TOTAL_BYTES));
                if (!shmBase) {
                    CloseHandle(hMap);
                    hMap = nullptr;
                }
            }
        }

        IMediaSample* sample = nullptr;
        if (!m_allocator || FAILED(m_allocator->GetBuffer(&sample, nullptr, nullptr, 0)) || !sample) {
            Sleep(10);
            continue;
        }

        BYTE* dstBuf = nullptr;
        if (SUCCEEDED(sample->GetPointer(&dstBuf)) && dstBuf) {
            bool wroteLive = false;
            bool reconnecting = false;

            if (shmBase) {
                const SharedVideoHeader* hdr = reinterpret_cast<const SharedVideoHeader*>(shmBase);
                if (hdr->magic == SHM_MAGIC && hdr->version == SHM_VERSION) {
                    LONG st = InterlockedCompareExchange(const_cast<LONG*>(&hdr->state), 0, 0);
                    reconnecting = (st == 2);
                    if (st == 1) {
                        LONG slot = InterlockedCompareExchange(const_cast<LONG*>(&hdr->write_index), 0, 0);
                        slot = (slot >= 0 && slot < 3) ? slot : 0;
                        int src_w = InterlockedCompareExchange(const_cast<LONG*>(&hdr->width), 0, 0);
                        int src_h = InterlockedCompareExchange(const_cast<LONG*>(&hdr->height), 0, 0);
                        if (src_w > 0 && src_h > 0 && static_cast<size_t>(src_w) * static_cast<size_t>(src_h) * 2 <= SHM_SLOT_BYTES) {
                            const uint8_t* srcYuy2 = shmBase + SHM_HEADER_BYTES + static_cast<size_t>(slot) * SHM_SLOT_BYTES;
                            if (dst_yuy2 && src_w == dst_w && src_h == dst_h) {
                                memcpy(dstBuf, srcYuy2, static_cast<size_t>(dst_w) * static_cast<size_t>(dst_h) * 2);
                                wroteLive = true;
                            } else if (dst_yuy2) {
                                // Nearest macropixel scale YUY2 -> YUY2
                                for (int y = 0; y < dst_h; ++y) {
                                    int sy = (y * src_h) / dst_h;
                                    const uint8_t* srow = srcYuy2 + static_cast<size_t>(sy) * static_cast<size_t>(src_w) * 2;
                                    BYTE* drow = dstBuf + static_cast<size_t>(y) * static_cast<size_t>(dst_w) * 2;
                                    for (int x = 0; x < dst_w; x += 2) {
                                        int sx = ((x * src_w) / dst_w) & ~1;
                                        memcpy(drow + x * 2, srow + sx * 2, 4);
                                    }
                                }
                                wroteLive = true;
                            } else {
                                // Convert YUY2 -> bottom-up RGB32
                                for (int y = 0; y < dst_h; ++y) {
                                    int sy = (((dst_h - 1 - y) * src_h) / dst_h);
                                    const uint8_t* srow = srcYuy2 + static_cast<size_t>(sy) * static_cast<size_t>(src_w) * 2;
                                    BYTE* drow = dstBuf + static_cast<size_t>(y) * static_cast<size_t>(dst_w) * 4;
                                    for (int x = 0; x < dst_w; x += 2) {
                                        int sx = ((x * src_w) / dst_w) & ~1;
                                        int y0 = srow[sx * 2 + 0];
                                        int u  = srow[sx * 2 + 1];
                                        int y1 = srow[sx * 2 + 2];
                                        int v  = srow[sx * 2 + 3];
                                        YuvToBgr(y0, u, v, drow[x * 4 + 0], drow[x * 4 + 1], drow[x * 4 + 2]);
                                        drow[x * 4 + 3] = 255;
                                        if (x + 1 < dst_w) {
                                            YuvToBgr(y1, u, v, drow[(x + 1) * 4 + 0], drow[(x + 1) * 4 + 1], drow[(x + 1) * 4 + 2]);
                                            drow[(x + 1) * 4 + 3] = 255;
                                        }
                                    }
                                }
                                wroteLive = true;
                            }
                        }
                    }
                }
            }

            if (!wroteLive) {
                FillStandbyFrame(dstBuf, dst_w, dst_h, dst_yuy2, tick, reconnecting);
            }
            sample->SetActualDataLength(static_cast<long>(m_mt.lSampleSize));
            sample->SetSyncPoint(TRUE);

            REFERENCE_TIME rtStop = rtStart + frame_interval;
            sample->SetTime(&rtStart, &rtStop);
            rtStart = rtStop;
            tick++;

            if (m_memInput) {
                m_memInput->Receive(sample);
            }
        }
        sample->Release();

        // Pace to target ~30 FPS (33 ms)
        DWORD now = GetTickCount();
        DWORD elapsed = now - lastTickMs;
        if (elapsed < 33) {
            WaitForSingleObject(m_stopEvent, 33 - elapsed);
        }
        lastTickMs = GetTickCount();
    }

    if (shmBase) UnmapViewOfFile(shmBase);
    if (hMap) CloseHandle(hMap);
}

// ClassFactory for CoCreateInstance(CLSID_FujiCamVirtualCamera)
class FujiClassFactory : public IClassFactory {
    volatile LONG m_ref;
public:
    FujiClassFactory() : m_ref(1) { InterlockedIncrement(&g_dllRefCount); }
    virtual ~FujiClassFactory() { InterlockedDecrement(&g_dllRefCount); }

    STDMETHODIMP QueryInterface(REFIID riid, void** ppv) override {
        if (!ppv) return E_POINTER;
        if (riid == IID_IUnknown || riid == IID_IClassFactory) {
            *ppv = static_cast<IClassFactory*>(this);
            AddRef();
            return S_OK;
        }
        *ppv = nullptr;
        return E_NOINTERFACE;
    }
    STDMETHODIMP_(ULONG) AddRef() override { return InterlockedIncrement(&m_ref); }
    STDMETHODIMP_(ULONG) Release() override {
        ULONG r = InterlockedDecrement(&m_ref);
        if (r == 0) delete this;
        return r;
    }
    STDMETHODIMP CreateInstance(IUnknown* pUnkOuter, REFIID riid, void** ppv) override {
        if (!ppv) return E_POINTER;
        *ppv = nullptr;
        if (pUnkOuter) return CLASS_E_NOAGGREGATION;
        FujiCamFilter* filter = new FujiCamFilter();
        if (!filter) return E_OUTOFMEMORY;
        HRESULT hr = filter->QueryInterface(riid, ppv);
        filter->Release();
        return hr;
    }
    STDMETHODIMP LockServer(BOOL fLock) override {
        if (fLock) InterlockedIncrement(&g_dllRefCount);
        else InterlockedDecrement(&g_dllRefCount);
        return S_OK;
    }
};

extern "C" {

HRESULT __stdcall fujicam_dll_get_class_object(const GUID* rclsid, const GUID* riid, void** ppv) {
    if (!ppv || !rclsid || !riid) return E_POINTER;
    *ppv = nullptr;
    if (*rclsid != CLSID_FujiCamVirtualCamera) return CLASS_E_CLASSNOTAVAILABLE;
    FujiClassFactory* factory = new FujiClassFactory();
    if (!factory) return E_OUTOFMEMORY;
    HRESULT hr = factory->QueryInterface(*riid, ppv);
    factory->Release();
    return hr;
}

HRESULT __stdcall fujicam_dll_can_unload_now() {
    return (g_dllRefCount == 0) ? S_OK : S_FALSE;
}

HRESULT __stdcall fujicam_dll_register_server() {
    HMODULE hMod = nullptr;
    if (!GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            reinterpret_cast<LPCWSTR>(&fujicam_dll_register_server),
            &hMod)) {
        return HRESULT_FROM_WIN32(GetLastError());
    }

    wchar_t dllPath[MAX_PATH] = {};
    if (GetModuleFileNameW(hMod, dllPath, MAX_PATH) == 0) {
        return HRESULT_FROM_WIN32(GetLastError());
    }

    const wchar_t* clsidKey = L"CLSID\\{8F4C7F92-4E3B-4A91-9D6B-2F1E8A30C5D1}";
    const wchar_t* inprocKey = L"CLSID\\{8F4C7F92-4E3B-4A91-9D6B-2F1E8A30C5D1}\\InprocServer32";

    HKEY hKey = nullptr;
    LSTATUS st = RegCreateKeyExW(HKEY_CLASSES_ROOT, clsidKey, 0, nullptr, 0, KEY_WRITE, nullptr, &hKey, nullptr);
    if (st != ERROR_SUCCESS) return HRESULT_FROM_WIN32(st);
    RegSetValueExW(hKey, nullptr, 0, REG_SZ, reinterpret_cast<const BYTE*>(kFriendlyName),
                   static_cast<DWORD>((wcslen(kFriendlyName) + 1) * sizeof(wchar_t)));
    RegCloseKey(hKey);

    st = RegCreateKeyExW(HKEY_CLASSES_ROOT, inprocKey, 0, nullptr, 0, KEY_WRITE, nullptr, &hKey, nullptr);
    if (st != ERROR_SUCCESS) return HRESULT_FROM_WIN32(st);
    RegSetValueExW(hKey, nullptr, 0, REG_SZ, reinterpret_cast<const BYTE*>(dllPath),
                   static_cast<DWORD>((wcslen(dllPath) + 1) * sizeof(wchar_t)));
    const wchar_t* model = L"Both";
    RegSetValueExW(hKey, L"ThreadingModel", 0, REG_SZ, reinterpret_cast<const BYTE*>(model),
                   static_cast<DWORD>((wcslen(model) + 1) * sizeof(wchar_t)));
    RegCloseKey(hKey);

    HRESULT hr = CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);
    const bool needUninit = SUCCEEDED(hr);

    IFilterMapper2* fm2 = nullptr;
    hr = CoCreateInstance(CLSID_FilterMapper2, nullptr, CLSCTX_INPROC_SERVER, IID_IFilterMapper2, reinterpret_cast<void**>(&fm2));
    if (SUCCEEDED(hr) && fm2) {
        REGPINTYPES pinTypes[2] = {
            {&MEDIATYPE_Video, &MEDIASUBTYPE_YUY2},
            {&MEDIATYPE_Video, &MEDIASUBTYPE_RGB32},
        };
        REGFILTERPINS2 regPin = {};
        regPin.dwFlags = REG_PINFLAG_B_OUTPUT;
        regPin.cInstances = 1;
        regPin.nMediaTypes = 2;
        regPin.lpMediaType = pinTypes;
        regPin.lpMedium = nullptr;
        regPin.clsPinCategory = &PIN_CATEGORY_CAPTURE;

        REGFILTER2 rf2 = {};
        rf2.dwVersion = 2;
        rf2.dwMerit = MERIT_NORMAL;
        rf2.cPins2 = 1;
        rf2.rgPins2 = &regPin;

        fm2->UnregisterFilter(&CLSID_VideoInputDeviceCategory, nullptr, CLSID_FujiCamVirtualCamera);
        hr = fm2->RegisterFilter(
            CLSID_FujiCamVirtualCamera,
            kFriendlyName,
            nullptr,
            &CLSID_VideoInputDeviceCategory,
            nullptr,
            &rf2
        );
        fm2->Release();
    }

    if (needUninit) CoUninitialize();
    return hr;
}

HRESULT __stdcall fujicam_dll_unregister_server() {
    HRESULT hr = CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);
    const bool needUninit = SUCCEEDED(hr);

    IFilterMapper2* fm2 = nullptr;
    if (SUCCEEDED(CoCreateInstance(CLSID_FilterMapper2, nullptr, CLSCTX_INPROC_SERVER, IID_IFilterMapper2, reinterpret_cast<void**>(&fm2))) && fm2) {
        fm2->UnregisterFilter(&CLSID_VideoInputDeviceCategory, nullptr, CLSID_FujiCamVirtualCamera);
        fm2->Release();
    }
    if (needUninit) CoUninitialize();

    RegDeleteKeyW(HKEY_CLASSES_ROOT, L"CLSID\\{8F4C7F92-4E3B-4A91-9D6B-2F1E8A30C5D1}\\InprocServer32");
    RegDeleteKeyW(HKEY_CLASSES_ROOT, L"CLSID\\{8F4C7F92-4E3B-4A91-9D6B-2F1E8A30C5D1}");
    return S_OK;
}

} // extern "C"

#endif // _WIN32
