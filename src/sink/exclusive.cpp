// Optional native 44.1 kHz stereo endpoint for the Rust mixer. The Soloist
// capture path must keep its own shared endpoint, so it never calls this.
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <mmdeviceapi.h>
#include <audioclient.h>
#include <avrt.h>
#include <wrl.h>
#include <algorithm>
#include <cmath>
#include <cstdint>
#include <vector>

using Microsoft::WRL::ComPtr;
namespace {
using Fill = int (*)(void*, float*, unsigned);
struct Event {
    HANDLE value = CreateEventW(nullptr, FALSE, FALSE, nullptr);
    ~Event() { if (value) CloseHandle(value); }
};
struct Priority {
    DWORD task = 0;
    HANDLE handle = AvSetMmThreadCharacteristicsW(L"Pro Audio", &task);
    ~Priority() { if (handle) AvRevertMmThreadCharacteristics(handle); }
};
HRESULT play(void* state, Fill fill) {
    ComPtr<IMMDeviceEnumerator> devices;
    HRESULT hr = CoCreateInstance(__uuidof(MMDeviceEnumerator), nullptr, CLSCTX_ALL,
                                  IID_PPV_ARGS(&devices));
    if (FAILED(hr)) return hr;
    ComPtr<IMMDevice> endpoint;
    hr = devices->GetDefaultAudioEndpoint(eRender, eConsole, &endpoint);
    if (FAILED(hr)) return hr;
    Event request;
    if (!request.value) return E_FAIL;
    ComPtr<IAudioClient> client;
    auto activate = [&]() {
        client.Reset();
        return endpoint->Activate(__uuidof(IAudioClient), CLSCTX_ALL, nullptr,
                                  reinterpret_cast<void**>(client.GetAddressOf()));
    };
    if (FAILED(hr = activate())) return hr;
    WAVEFORMATEXTENSIBLE fmt{};
    auto& w = fmt.Format;
    w.wFormatTag = WAVE_FORMAT_EXTENSIBLE;
    w.nChannels = 2;
    w.nSamplesPerSec = 44100;
    w.wBitsPerSample = 32;
    w.nBlockAlign = 8;
    w.nAvgBytesPerSec = 8 * 44100;
    w.cbSize = sizeof(fmt) - sizeof(w);
    fmt.dwChannelMask = SPEAKER_FRONT_LEFT | SPEAKER_FRONT_RIGHT;
    // The WAVEFORMATEXTENSIBLE subtype is the format tag in the media-type GUID.
    fmt.SubFormat = {WAVE_FORMAT_IEEE_FLOAT, 0, 0x0010, {0x80,0,0,0xaa,0,0x38,0x9b,0x71}};
    fmt.Samples.wValidBitsPerSample = 32;
    constexpr auto mode = AUDCLNT_SHAREMODE_EXCLUSIVE;
    if (client->IsFormatSupported(mode, &w, nullptr) != S_OK) {
        fmt.SubFormat.Data1 = WAVE_FORMAT_PCM;
        if (client->IsFormatSupported(mode, &w, nullptr) != S_OK) {
            fmt.Samples.wValidBitsPerSample = 24;
            if (client->IsFormatSupported(mode, &w, nullptr) != S_OK)
                return AUDCLNT_E_UNSUPPORTED_FORMAT;
        }
    }
    REFERENCE_TIME period = 0, minimum = 0;
    if (FAILED(hr = client->GetDevicePeriod(&period, &minimum))) return hr;
    period = std::max(period, minimum);
    auto initialize = [&]() {
        return client->Initialize(mode, AUDCLNT_STREAMFLAGS_EVENTCALLBACK, period, period, &w, nullptr);
    };
    hr = initialize();
    UINT32 frames = 0;
    if (hr == AUDCLNT_E_BUFFER_SIZE_NOT_ALIGNED) {
        if (FAILED(hr = client->GetBufferSize(&frames))) return hr;
        period = (10000000LL * frames + 22050) / 44100;
        if (FAILED(hr = activate())) return hr;
        hr = initialize();
    }
    if (FAILED(hr)) return hr;
    if (FAILED(hr = client->GetBufferSize(&frames))) return hr;
    if (!frames || frames > 44100) return E_FAIL;
    if (FAILED(hr = client->SetEventHandle(request.value))) return hr;
    ComPtr<IAudioRenderClient> output;
    if (FAILED(hr = client->GetService(IID_PPV_ARGS(&output)))) return hr;
    BYTE* bytes = nullptr;
    if (FAILED(hr = output->GetBuffer(frames, &bytes))) return hr;
    if (FAILED(hr = output->ReleaseBuffer(frames, AUDCLNT_BUFFERFLAGS_SILENT))) return hr;
    std::vector<float> scratch(2 * frames);
    Priority priority;
    if (FAILED(hr = client->Start())) return hr;
    if (fill(state, nullptr, 0)) {
        while (true) {
            if (WaitForSingleObject(request.value, 500) != WAIT_OBJECT_0) { hr = E_FAIL; break; }
            if (!fill(state, scratch.data(), 2 * frames)) break;
            if (FAILED(hr = output->GetBuffer(frames, &bytes))) break;
            if (fmt.SubFormat.Data1 == WAVE_FORMAT_IEEE_FLOAT) {
                memcpy(bytes, scratch.data(), scratch.size() * sizeof(float));
            } else {
                const int scale = fmt.Samples.wValidBitsPerSample == 24 ? 256 : 1;
                auto dest = reinterpret_cast<int32_t*>(bytes);
                for (size_t i = 0; i < scratch.size(); ++i) {
                    const double v = std::isfinite(scratch[i]) ? scratch[i] : 0.;
                    const double sample = std::clamp(std::round(v * (2147483648. / scale)),
                        -2147483648. / scale, 2147483648. / scale - 1.);
                    dest[i] = static_cast<int32_t>(sample) * scale;
                }
            }
            if (FAILED(hr = output->ReleaseBuffer(frames, 0))) break;
        }
    }
    client->Stop();
    return hr;
}
}
extern "C" int rustifly_exclusive(void* context, Fill fill) noexcept {
    HRESULT hr = CoInitializeEx(nullptr, COINIT_MULTITHREADED);
    if (FAILED(hr)) return hr;
    try { hr = play(context, fill); } catch (...) { hr = E_FAIL; }
    CoUninitialize();
    return hr;
}
