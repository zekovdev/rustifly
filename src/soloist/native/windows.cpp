// Plays our own Soloist child through Rustifly's equalizer and volume.
//
// Windows has no way to take a process's sound away from its output, only to
// listen to it (process loopback). So Soloist's audio session is turned down
// until nobody can hear it, which floating point carries without loss; what
// is captured is turned back up, handed to the Rust DSP, and played here.
//
// How far the loopback is turned down with the session is not documented, and
// guessing wrong would be loud. It is measured first, with a tone of our own
// that is just as inaudible. When the result is not one we know, Soloist's
// ordinary output is left alone.
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include "audio.h"
#include <windows.h>
#include <mmdeviceapi.h>
#include <audioclient.h>
#include <audioclientactivationparams.h>
#include <audiopolicy.h>
#include <endpointvolume.h>
#include <avrt.h>
#include <wrl.h>
#include <wrl/implements.h>
#include <algorithm>
#include <atomic>
#include <cmath>
#include <map>
#include <optional>
#include <string>
#include <vector>
using namespace Microsoft::WRL;
namespace {
// Soloist's own output while ours plays: 100 dB down.
constexpr float QUIET = 1e-5f;
constexpr double PI = 3.14159265358979323846;
// How long a lower Windows volume is held back from the makeup gain, and how
// long the capture still carries sound from before the session went quiet.
constexpr ULONGLONG SETTLE_MS = 80;

void check(HRESULT result) { if (FAILED(result)) throw result; }
struct Handle {
    HANDLE value = CreateEvent(nullptr, FALSE, FALSE, nullptr);
    ~Handle() { if (value) CloseHandle(value); }
    Handle(const Handle &) = delete;
    Handle() = default;
};
struct Activation : RuntimeClass<RuntimeClassFlags<ClassicCom>, IActivateAudioInterfaceCompletionHandler, FtmBase> {
    Handle done;
    HRESULT result = E_PENDING;
    ComPtr<IAudioClient> client;
    STDMETHODIMP ActivateCompleted(IActivateAudioInterfaceAsyncOperation *operation) override {
        ComPtr<IUnknown> object;
        HRESULT activated = E_FAIL;
        result = operation->GetActivateResult(&activated, &object);
        if (SUCCEEDED(result)) result = activated;
        if (SUCCEEDED(result)) result = object.As(&client);
        SetEvent(done.value);
        return S_OK;
    }
};

// Told by Windows, so that a changed output is noticed before it is heard.
struct Changes : RuntimeClass<RuntimeClassFlags<ClassicCom>, IMMNotificationClient> {
    std::atomic<bool> changed{false};
    Handle ready;
    void notify() {
        changed = true;
        if (ready.value) SetEvent(ready.value);
    }
    STDMETHODIMP OnDefaultDeviceChanged(EDataFlow flow, ERole, LPCWSTR) override {
        if (flow == eRender) notify();
        return S_OK;
    }
    STDMETHODIMP OnDeviceStateChanged(LPCWSTR, DWORD) override { notify(); return S_OK; }
    STDMETHODIMP OnDeviceAdded(LPCWSTR) override { notify(); return S_OK; }
    STDMETHODIMP OnDeviceRemoved(LPCWSTR) override { notify(); return S_OK; }
    STDMETHODIMP OnPropertyValueChanged(LPCWSTR, const PROPERTYKEY) override { return S_OK; }
};

struct Worker {
    void *context;
    Control control;
    HANDLE wake;
    bool stopped() const { return (control(context) & 1) != 0; }
    bool playing() const { return (control(context) & 3) == 2; }
    bool pure() const { return (control(context) & 4) != 0; }
};

WAVEFORMATEXTENSIBLE float_format(DWORD rate, WORD channels, DWORD mask) {
    WAVEFORMATEXTENSIBLE format{};
    format.Format.wFormatTag = WAVE_FORMAT_EXTENSIBLE;
    format.Format.nChannels = channels;
    format.Format.nSamplesPerSec = rate;
    format.Format.wBitsPerSample = 32;
    format.Format.nBlockAlign = static_cast<WORD>(channels * 4);
    format.Format.nAvgBytesPerSec = rate * channels * 4;
    format.Format.cbSize = sizeof format - sizeof format.Format;
    format.Samples.wValidBitsPerSample = 32;
    format.dwChannelMask = mask;
    format.SubFormat = {0x00000003, 0x0000, 0x0010, {0x80, 0x00, 0x00, 0xaa, 0x00, 0x38, 0x9b, 0x71}};
    return format;
}

std::wstring name(IMMDevice *device) {
    LPWSTR text = nullptr;
    check(device->GetId(&text));
    std::wstring id(text);
    CoTaskMemFree(text);
    return id;
}

// Finds the output the child plays on. That need not be the default one:
// Windows' own volume mixer and programs such as SteelSeries Sonar send each
// program to a device of its own, and move it while it plays.
struct Outputs {
    struct Entry { ComPtr<IMMDevice> device; ComPtr<IAudioSessionManager2> sessions; std::wstring id; };
    ComPtr<IMMDeviceEnumerator> devices;
    std::vector<Entry> entries;
    Outputs() {
        check(CoCreateInstance(__uuidof(MMDeviceEnumerator), nullptr, CLSCTX_ALL, IID_PPV_ARGS(&devices)));
        ComPtr<IMMDeviceCollection> all;
        UINT count = 0;
        check(devices->EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE, &all));
        check(all->GetCount(&count));
        for (UINT index = 0; index < count; ++index) {
            Entry entry;
            if (FAILED(all->Item(index, &entry.device))
                || FAILED(entry.device->Activate(__uuidof(IAudioSessionManager2), CLSCTX_ALL, nullptr, &entry.sessions))) continue;
            entry.id = name(entry.device.Get());
            entries.push_back(entry);
        }
    }
    // The device with a session of the child that is playing now, if any.
    const Entry *playing(uint32_t pid) const {
        for (const auto &entry : entries) {
            ComPtr<IAudioSessionEnumerator> list;
            int count = 0;
            if (FAILED(entry.sessions->GetSessionEnumerator(&list)) || FAILED(list->GetCount(&count))) continue;
            for (int index = 0; index < count; ++index) {
                ComPtr<IAudioSessionControl> session;
                ComPtr<IAudioSessionControl2> details;
                DWORD owner = 0;
                AudioSessionState state = AudioSessionStateInactive;
                if (SUCCEEDED(list->GetSession(index, &session)) && SUCCEEDED(session.As(&details))
                    && SUCCEEDED(details->GetProcessId(&owner)) && owner == pid
                    && SUCCEEDED(session->GetState(&state)) && state == AudioSessionStateActive) return &entry;
            }
        }
        return nullptr;
    }
    // Where the child plays, or would by default.
    ComPtr<IMMDevice> choose(uint32_t pid) const {
        if (const auto *entry = playing(pid)) return entry->device;
        ComPtr<IMMDevice> device;
        check(devices->GetDefaultAudioEndpoint(eRender, eMultimedia, &device));
        return device;
    }
};

// One output device, with its volume and the sessions on it.
struct Device {
    ComPtr<IMMDevice> device;
    ComPtr<IAudioEndpointVolume> volume;
    ComPtr<IAudioSessionManager2> sessions;
    std::wstring id;
    DWORD rate = 48000;
    WORD channels = 2;
    DWORD mask = 3;
    UINT volumes = 0;

    explicit Device(ComPtr<IMMDevice> chosen) : device(std::move(chosen)) {
        id = name(device.Get());
        check(device->Activate(__uuidof(IAudioEndpointVolume), CLSCTX_ALL, nullptr, &volume));
        check(device->Activate(__uuidof(IAudioSessionManager2), CLSCTX_ALL, nullptr, &sessions));
        check(volume->GetChannelCount(&volumes));
        ComPtr<IAudioClient> client;
        check(device->Activate(__uuidof(IAudioClient), CLSCTX_ALL, nullptr, &client));
        WAVEFORMATEX *mix = nullptr;
        check(client->GetMixFormat(&mix));
        // Every channel is captured: folding them to two would change levels.
        if (mix->nChannels >= 2 && mix->nChannels <= 8 && mix->nSamplesPerSec >= 44100 && mix->nSamplesPerSec <= 192000) {
            rate = mix->nSamplesPerSec;
            channels = mix->nChannels;
            mask = mix->wFormatTag == WAVE_FORMAT_EXTENSIBLE
                ? reinterpret_cast<WAVEFORMATEXTENSIBLE *>(mix)->dwChannelMask
                : (channels == 2 ? 3u : 0u);
        }
        CoTaskMemFree(mix);
    }
    // The Windows volume of one side, as a gain. Zero when muted.
    double level(UINT channel) const {
        BOOL muted = FALSE;
        float decibels = 0;
        if (FAILED(volume->GetMute(&muted)) || muted) return 0;
        HRESULT read = channel < volumes ? volume->GetChannelVolumeLevel(channel, &decibels) : volume->GetMasterVolumeLevel(&decibels);
        float scalar = 0;
        if (FAILED(read) || FAILED(volume->GetMasterVolumeLevelScalar(&scalar)) || scalar <= 0) return 0;
        return std::pow(10.0, decibels / 20.0);
    }
    // Sets the volume of the child's sessions here. Returns whether it has any.
    bool turn(uint32_t pid, float wanted, bool only_quiet = false) const {
        ComPtr<IAudioSessionEnumerator> list;
        int count = 0;
        if (FAILED(sessions->GetSessionEnumerator(&list)) || FAILED(list->GetCount(&count))) return false;
        bool found = false;
        for (int index = 0; index < count; ++index) {
            ComPtr<IAudioSessionControl> session;
            ComPtr<IAudioSessionControl2> details;
            ComPtr<ISimpleAudioVolume> fader;
            DWORD owner = 0;
            if (FAILED(list->GetSession(index, &session)) || FAILED(session.As(&details))
                || FAILED(details->GetProcessId(&owner)) || owner != pid || FAILED(session.As(&fader))) continue;
            float now = 1;
            if (FAILED(fader->GetMasterVolume(&now))) continue;
            if (only_quiet && now > QUIET * 100) continue;
            if (std::fabs(now - wanted) > wanted * 0.01f && FAILED(fader->SetMasterVolume(wanted, nullptr))) continue;
            found = true;
        }
        return found;
    }
};

// What a process plays, before it reaches the speakers.
struct Capture {
    ComPtr<IAudioClient> client;
    ComPtr<IAudioCaptureClient> packets;
    Handle ready;
    WORD channels;
    Capture(uint32_t pid, const Device &device, const Worker &worker) : channels(device.channels) {
        auto activation = Make<Activation>();
        if (!activation || !activation->done.value || !ready.value) throw E_OUTOFMEMORY;
        AUDIOCLIENT_ACTIVATION_PARAMS parameters{};
        parameters.ActivationType = AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK;
        parameters.ProcessLoopbackParams.TargetProcessId = pid;
        parameters.ProcessLoopbackParams.ProcessLoopbackMode = PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE;
        PROPVARIANT property{};
        property.vt = VT_BLOB;
        property.blob.cbSize = sizeof parameters;
        property.blob.pBlobData = reinterpret_cast<BYTE *>(&parameters);
        ComPtr<IActivateAudioInterfaceAsyncOperation> operation;
        check(ActivateAudioInterfaceAsync(VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, __uuidof(IAudioClient), &property, activation.Get(), &operation));
        const auto deadline = GetTickCount64() + 10000;
        while (WaitForSingleObject(activation->done.value, 50) != WAIT_OBJECT_0) {
            if (worker.stopped() || GetTickCount64() >= deadline) throw HRESULT_FROM_WIN32(ERROR_TIMEOUT);
        }
        check(activation->result);
        client = activation->client;
        auto format = float_format(device.rate, device.channels, device.mask);
        check(client->Initialize(AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_EVENTCALLBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
            0, 0, &format.Format, nullptr));
        check(client->GetService(IID_PPV_ARGS(&packets)));
        check(client->SetEventHandle(ready.value));
    }
    ~Capture() { if (client) client->Stop(); }
    // The next packet's front pair, or false when none waits.
    bool next(std::vector<float> &pair, bool &gap) {
        UINT32 waiting = 0;
        check(packets->GetNextPacketSize(&waiting));
        if (!waiting) return false;
        BYTE *data = nullptr;
        UINT32 frames = 0;
        DWORD flags = 0;
        check(packets->GetBuffer(&data, &frames, &flags, nullptr, nullptr));
        // Bound allocations even if a driver reports an invalid packet.
        if (frames > 96000) { packets->ReleaseBuffer(frames); throw E_UNEXPECTED; }
        const size_t count = static_cast<size_t>(frames) * 2;
        if ((flags & AUDCLNT_BUFFERFLAGS_SILENT) || !data) {
            pair.assign(count, 0.f);
        } else if (channels == 2) {
            const auto *source = reinterpret_cast<const float *>(data);
            pair.assign(source, source + count);
        } else {
            pair.resize(count);
            auto source = reinterpret_cast<const float *>(data);
            for (UINT32 frame = 0; frame < frames; ++frame) {
                pair[frame * 2] = source[frame * channels];
                pair[frame * 2 + 1] = source[frame * channels + 1];
            }
        }
        gap = (flags & AUDCLNT_BUFFERFLAGS_DATA_DISCONTINUITY) != 0;
        check(packets->ReleaseBuffer(frames));
        return true;
    }
    // Reset can succeed yet leave process loopback silent after Start on
    // Windows, so what is left over is read instead.
    void rest(std::vector<float> &scratch) {
        check(client->Stop());
        bool gap = false;
        while (next(scratch, gap)) {}
    }
};

struct Output {
    ComPtr<IAudioClient> client;
    ComPtr<IAudioRenderClient> buffer;
    UINT32 size = 0;
    UINT32 cushion = 0;
    bool running = false;
    bool dry = false, short_write = false;
    UINT32 queued = 0;
    // Asked for, and granted: not every device takes a raw stream.
    const bool wanted;
    bool raw = false;
    Output(const Device &device, const GUID *session, bool pure = false) : wanted(pure) {
        raw = pure && open(device, session, true);
        if (!raw) open(device, session, false);
        check(client->GetService(IID_PPV_ARGS(&buffer)));
        check(client->GetBufferSize(&size));
        cushion = std::min(size / 2, static_cast<UINT32>(device.rate / 40));
    }
    // A raw stream passes by the sound effects of Windows and the driver.
    // Returns false when the device refuses one; an ordinary stream throws.
    bool open(const Device &device, const GUID *session, bool bypass) {
        client.Reset();
        check(device.device->Activate(__uuidof(IAudioClient), CLSCTX_ALL, nullptr, &client));
        if (bypass) {
            ComPtr<IAudioClient2> modern;
            AudioClientProperties properties{};
            properties.cbSize = sizeof(properties);
            properties.eCategory = AudioCategory_Other;
            properties.Options = AUDCLNT_STREAMOPTIONS_RAW;
            if (FAILED(client.As(&modern)) || FAILED(modern->SetClientProperties(&properties))) return false;
        }
        auto format = float_format(device.rate, 2, 3);
        const HRESULT opened = client->Initialize(AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY | AUDCLNT_STREAMFLAGS_NOPERSIST,
            1200000, 0, &format.Format, session);
        if (bypass && FAILED(opened)) return false;
        check(opened);
        return true;
    }
    ~Output() { if (client) client->Stop(); }
    void silence(UINT32 frames) {
        BYTE *data = nullptr;
        if (frames && SUCCEEDED(buffer->GetBuffer(frames, &data))) buffer->ReleaseBuffer(frames, AUDCLNT_BUFFERFLAGS_SILENT);
    }
    void play(const std::vector<float> &pair) {
        UINT32 waiting = 0;
        check(client->GetCurrentPadding(&waiting));
        // Start a little behind, and again after running dry, so that one
        // late packet is not heard.
        dry = running && waiting == 0;
        if (dry) cushion = std::min(size / 2, cushion + std::max<UINT32>(1, cushion / 4));
        if (waiting == 0) { silence(cushion); waiting = cushion; }
        queued = waiting;
        short_write = pair.size() / 2 > size - waiting;
        const auto frames = std::min(static_cast<UINT32>(pair.size() / 2), size - waiting);
        if (frames) {
            BYTE *data = nullptr;
            check(buffer->GetBuffer(frames, &data));
            std::copy_n(pair.begin(), static_cast<size_t>(frames) * 2, reinterpret_cast<float *>(data));
            check(buffer->ReleaseBuffer(frames, 0));
        }
        if (!running) { check(client->Start()); running = true; }
    }
    void rest() {
        if (!running) return;
        client->Stop();
        client->Reset();
        running = false;
    }
};

// How a session's volume, and the Windows volume, reach the loopback.
struct Law {
    double session = 0;
    bool endpoint = false;
};

// Plays a tone nobody can hear and compares what comes back with what the
// known ways of applying the two volumes would give.
//
// Soloist is a child of ours, so the loopback of this process has it too. Its
// session is kept down meanwhile, which also covers the moment after the
// output has changed, and the tone is where music has next to nothing.
bool measure(uint32_t pid, const Device &device, const Worker &worker, Law &law) {
    device.turn(pid, QUIET);
    const double level = device.level(0);
    if (level < 1e-4) return false;
    GUID session;
    check(CoCreateGuid(&session));
    Output tone(device, &session);
    ComPtr<ISimpleAudioVolume> fader;
    check(tone.client->GetService(IID_PPV_ARGS(&fader)));
    check(fader->SetMasterVolume(QUIET, nullptr));
    float quiet = QUIET;
    check(fader->GetMasterVolume(&quiet));
    Capture capture(GetCurrentProcessId(), device, worker);
    check(capture.client->Start());
    const double step = 2 * PI * 15000 / device.rate;
    double phase = 0;
    std::vector<float> out, in;
    std::vector<double> heard;
    const size_t skip = device.rate / 10, wanted = device.rate / 10;
    const auto deadline = GetTickCount64() + 2000;
    while (heard.size() < skip + wanted) {
        if (worker.stopped() || GetTickCount64() > deadline) return false;
        device.turn(pid, QUIET);
        UINT32 waiting = 0;
        check(tone.client->GetCurrentPadding(&waiting));
        out.resize(static_cast<size_t>(tone.size - waiting) * 2);
        for (size_t frame = 0; frame < out.size() / 2; ++frame) {
            out[frame * 2] = out[frame * 2 + 1] = static_cast<float>(0.5 * std::sin(phase));
            phase = std::fmod(phase + step, 2 * PI);
        }
        if (!out.empty()) tone.play(out);
        WaitForSingleObject(capture.ready.value, 20);
        bool gap = false;
        while (capture.next(in, gap)) {
            for (size_t frame = 0; frame < in.size() / 2; ++frame)
                // Counted from the first sound, not from the first packet.
                if (!heard.empty() || in[frame * 2] != 0.f) heard.push_back(in[frame * 2]);
        }
    }
    double cosine = 0, sine = 0;
    for (size_t frame = 0; frame < wanted; ++frame) {
        cosine += heard[skip + frame] * std::cos(step * frame);
        sine += heard[skip + frame] * std::sin(step * frame);
    }
    const double gain = 2 * std::sqrt(cosine * cosine + sine * sine) / wanted / 0.5;
    const Law known[] = {{double(quiet) * quiet, true}, {quiet, true}, {double(quiet) * quiet, false}, {quiet, false}};
    for (const auto &candidate : known) {
        const double expected = candidate.session * (candidate.endpoint ? level : 1.0);
        if (std::fabs(gain / expected - 1) < 0.04) { law = candidate; return true; }
    }
    return false;
}

// The gain that undoes the Windows volume. A rise is followed at once and a
// fall only after the capture has caught up, so that it errs on the quiet side.
struct Makeup {
    double held[2] = {0, 0}, applied[2] = {0, 0};
    ULONGLONG since[2] = {0, 0};
    void apply(std::vector<float> &pair, const Device &device, const Law &law) {
        const auto now = GetTickCount64();
        double from[2];
        for (UINT side = 0; side < 2; ++side) {
            const double level = law.endpoint ? device.level(side) : 1.0;
            if (level >= held[side]) { held[side] = level; since[side] = now; }
            else if (now - since[side] > SETTLE_MS) { held[side] = level; since[side] = now; }
            const double target = held[side] < 1e-4 ? 0 : 1 / (law.session * held[side]);
            // Down at once, up across the packet.
            from[side] = std::min(applied[side], target);
            applied[side] = target;
        }
        // Most packets need no ramp. Keep the same double precision gain
        // while walking both interleaved channels in one pass.
        if (from[0] == applied[0] && from[1] == applied[1]) {
            for (size_t i = 0; i < pair.size(); i += 2) {
                pair[i] = static_cast<float>(pair[i] * applied[0]);
                pair[i + 1] = static_cast<float>(pair[i + 1] * applied[1]);
            }
            return;
        }
        const double frames = std::max<double>(1, static_cast<double>(pair.size() / 2));
        for (UINT side = 0; side < 2; ++side) {
            for (size_t frame = 0; frame < pair.size() / 2; ++frame) {
                auto &sample = pair[frame * 2 + side];
                sample = static_cast<float>(sample * (from[side] + (applied[side] - from[side]) * (frame + 1) / frames));
            }
        }
    }
};

// Leaves Soloist's ordinary output alone, but for a volume kept by Windows
// from a run that ended without giving it back.
void stand_by(uint32_t pid, const Worker &worker) {
    while (!worker.stopped()) {
        if (worker.playing()) {
            try {
                Outputs outputs;
                for (const auto &entry : outputs.entries) Device(entry.device).turn(pid, 1.f, true);
            } catch (HRESULT) {}
        }
        for (int wait = 0; wait < 8 && !worker.stopped(); ++wait) Sleep(25);
    }
}

// Plays the child on the device of the moment. Returns once told to stop, or
// when the child has moved to another device.
void route(uint32_t pid, const Outputs &outputs, const Device &device, const Law &law, const Worker &worker, const Changes &changes, Process process, Event event, bool &routed) {
    Capture capture(pid, device, worker);
    std::optional<Output> output;
    const auto connect = [&](bool pure) {
        output.reset();
        output.emplace(device, nullptr, pure);
        event(worker.context, output->raw ? 9 : 8);
    };
    connect(worker.pure());
    Makeup makeup;
    std::vector<float> samples;
    bool playing = false, quiet = false;
    ULONGLONG quiet_since = 0, looked = 0;
    while (!worker.stopped()) {
        const bool wanted = worker.playing();
        if (wanted != playing) {
            if (wanted) check(capture.client->Start());
            else { capture.rest(samples); output->rest(); event(worker.context, 2); }
            playing = wanted;
            looked = 0;
        }
        if (!playing) {
            if (changes.changed) return;
            // The state flags are authoritative. Both events latch changes
            // between checking those flags and entering the wait.
            HANDLE handles[] = {worker.wake, changes.ready.value};
            if (!handles[0] || !handles[1] ||
                WaitForMultipleObjects(2, handles, FALSE, INFINITE) == WAIT_FAILED) Sleep(25);
            continue;
        }
        if (changes.changed) return;
        const auto now = GetTickCount64();
        if (now - looked >= (quiet ? 1000u : 15u)) {
            looked = now;
            const auto *plays_on = outputs.playing(pid);
            if (plays_on && plays_on->id != device.id) return;
            const bool found = device.turn(pid, QUIET);
            if (found && !quiet) quiet_since = GetTickCount64();
            quiet = found;
        }
        WaitForSingleObject(capture.ready.value, 50);
        bool gap = false;
        while (worker.playing() && capture.next(samples, gap)) {
            if (gap) {
                if (routed) event(worker.context, 5);
                event(worker.context, 2);
            }
            // Still at Soloist's own level, which was heard as it was.
            if (!quiet || GetTickCount64() - quiet_since < SETTLE_MS) continue;
            const bool sounding = !routed && std::any_of(samples.begin(), samples.end(), [](float x) { return x != 0.f; });
            makeup.apply(samples, device, law);
            process(worker.context, samples.data(), samples.size(), device.rate);
            // A pause may have arrived inside the callback. Let rest()
            // discard the backlog before submitting anything else.
            if (!worker.playing()) break;
            // Pure has been turned on or off: the stream is opened anew.
            if (worker.pure() != output->wanted) connect(worker.pure());
            output->play(samples);
            if (output->dry) event(worker.context, 6);
            if (output->short_write) event(worker.context, 7);
            event(worker.context, 1000u + output->queued * 1000u / device.rate);
            if (sounding) { routed = true; event(worker.context, 1); }
        }
    }
}
}

extern "C" int rustifly_soloist_audio(uint32_t pid, void *context, Control control, Process process, Event event, void *wake, Endpoint endpoint) {
    HRESULT com = CoInitializeEx(nullptr, COINIT_MULTITHREADED);
    if (FAILED(com)) return static_cast<int>(com);
    DWORD task = 0;
    HANDLE priority = AvSetMmThreadCharacteristicsW(L"Pro Audio", &task);
    const Worker worker{context, control, wake};
    int result = 0;
    bool routed = false;
    int failures = 0, unknown = 0;
    ULONGLONG failed_at = 0;
    // Measured once per device, so that moving back is not heard.
    std::map<std::wstring, Law> laws;
    ComPtr<IMMDeviceEnumerator> devices;
    auto changes = Make<Changes>();
    if (SUCCEEDED(CoCreateInstance(__uuidof(MMDeviceEnumerator), nullptr, CLSCTX_ALL, IID_PPV_ARGS(&devices))))
        devices->RegisterEndpointNotificationCallback(changes.Get());
    while (!worker.stopped()) {
        try {
            changes->changed = false;
            Outputs outputs;
            Device device(outputs.choose(pid));
            Law law;
            const auto known = laws.find(device.id);
            const bool measured = known != laws.end();
            if (measured) law = known->second;
            if (measured || measure(pid, device, worker, law)) {
                laws[device.id] = law;
                unknown = 0;
                // Its session stays down afterwards. Soloist may be playing
                // at full level behind our fader, and a later run finds the
                // session and turns it up if it needs to.
                endpoint(context, device.id.data(), device.id.size());
                route(pid, outputs, device, law, worker, *changes.Get(), process, event, routed);
                continue;
            }
            if (worker.stopped()) break;
            // Muted, there is nothing to hear and nothing to measure: again
            // later. Heard but unknown, it stays with the ordinary output.
            if (device.level(0) >= 1e-4 && ++unknown >= 3) {
                if (routed) event(context, 3);
                else event(context, 4);
                stand_by(pid, worker);
                break;
            }
            for (int wait = 0; wait < 20 && !worker.stopped(); ++wait) Sleep(25);
        } catch (HRESULT error) {
            // A device unplugged or taken over: the next one, if one follows.
            const auto now = GetTickCount64();
            failures = now - failed_at < 10000 ? failures + 1 : 1;
            failed_at = now;
            if (failures >= 8) {
                result = static_cast<int>(error);
                event(context, routed ? 3 : 4);
                stand_by(pid, worker);
                break;
            }
            for (int wait = 0; wait < 10 && !worker.stopped(); ++wait) Sleep(25);
        } catch (...) {
            result = static_cast<int>(E_FAIL);
            event(context, routed ? 3 : 4);
            stand_by(pid, worker);
            break;
        }
    }
    if (devices) devices->UnregisterEndpointNotificationCallback(changes.Get());
    if (priority) AvRevertMmThreadCharacteristics(priority);
    CoUninitialize();
    return result;
}
