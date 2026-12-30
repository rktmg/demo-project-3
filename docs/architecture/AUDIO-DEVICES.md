# Audio devices

How YamAarStudio finds, names, chooses, saves and recovers audio devices on macOS, Windows and Linux. There is one device manager and one audio engine; each system only supplies a back-end.

## Parts

| Part | File | Job |
|---|---|---|
| Back-end interface | `yamaar-audio-io/src/device.rs` | `AudioBackend` (list outputs and inputs, capabilities, open), `DeviceInfo` (id, system name, default, kind, role, adapter), `Direction`, `Canonical` |
| Names and order | `labels.rs` | what each system's boxes show; pure, tested on every system |
| Device manager | `devices.rs` | `Manager`: list, choice, validation, fallback, disconnect and return; no threads, no files |
| macOS | `coreaudio.rs`, `mac_devices.rs` | CoreAudio property calls; sound through AudioQueue |
| Windows | `windows.rs`, `wasapi.rs`, `winmm.rs`, `mmdevice.rs`, `win_devices.rs` | MMDevice API for discovery; sound through WASAPI shared mode, or winmm where WASAPI does not open a device |
| Staying on a device | `relay.rs`, `watchdog.rs` | hands a stream another or a reopened device without stopping it (used by WASAPI); notices a queue that went silent (used by CoreAudio). Portable logic, tested on every system |
| Linux | `linux.rs`, `pulse.rs`, `jack.rs`, `alsa.rs`, `dl.rs` | PulseAudio or PipeWire, JACK, ALSA |
| Application | `yamaar-app/src/device_host.rs`, `gui/studio_shell/devices.rs`, `settings_io.rs` | streams, status, saving |
| Settings page | `yamaar-ui/src/settings/devices.rs` | `AudioView`: the same data on every system |

The id is what is saved, compared and opened. The shown name is never used to find a device.

## What the boxes show

| System | Audio Output Device | Audio Input Device |
|---|---|---|
| macOS | `Default Output`, `Built-in Output`, then every other device in CoreAudio's order | `No Input`, `Built-in Microphone`, then every other device in CoreAudio's order |
| Windows | `Default Output`, `Speakers (Realtek (R) Audio)`, then the other endpoints | `No Input`, `Microphone (Realtek (R) Audio)`, then the other endpoints |
| Linux | `Default Output`, then every device in the service's order | `No Input`, then every device in the service's order |

* **macOS**: the built-in entries are devices whose CoreAudio transport type is built-in; the internal speaker and microphone (data source `ispk`, `imic`) go before a built-in headphone socket or line input. Without such a device the entry reads "(not available)" and cannot be chosen. Every other device with channels in that direction follows under its CoreAudio name: USB, Thunderbolt, HDMI, Bluetooth, AirPlay, virtual and aggregate devices, a built-in headphone socket, and kinds CoreAudio adds later. Only devices that are dead or that CoreAudio marks as hidden are left out.
* **Windows**: an endpoint is the Realtek one when its adapter is Realtek by name or by vendor id 10EC, it is not on USB or Bluetooth and not a virtual device, and its form factor is speakers (or microphone). One endpoint per direction gets the fixed name: the plainly named one, else the default, else the first. Without a Realtek device nothing is shown in its place. All other endpoints keep the names Windows gives them.
* **Linux**: names are never changed. ALSA's `null`, rate converters, mixers and bridges to other services are not devices and are not offered; they can still be opened by id. An ALSA name without a sound card is offered only when `/etc/asound.conf`, `~/.asoundrc` or `~/.config/alsa/asoundrc` defines it.
* **Virtual devices** (loopbacks, null sinks, aggregates) are listed, because people use them, and the page says "This output is a virtual device, not hardware" while one plays.
* On every system, two devices with the same name get " (2)", " (3)".
* A chosen device that is gone stays in the box with "(not connected)" and cannot be picked. A chosen device the box would not offer (ALSA's `null` through `YAMAAR_AUDIO_DEVICE`) is shown while it is chosen.

## Default Output and No Input

`Default Output` opens the system's default device and follows it. macOS, PulseAudio and PipeWire move such a stream themselves when the default changes. WASAPI does not: the control thread opens the new default within 1.5 s and the audio thread takes it between two periods, so playback goes on. If the new default does not open, the stream stays where it is. `No Input` opens no capture device; playback is not affected.

If no sound server ran when the application started, `Default Output` first uses what there is (JACK or ALSA). When a server appears later, the stream moves to it as soon as nothing plays and nothing is recorded; a running transport is never interrupted for it.

## A chosen device is never replaced without a word

* **The stream says where it is.** Each open stream reports the device it is on and the interface it goes through (`device_id()`, `driver()`). The page's "Running on" line names that device, not the one the default setting points to. Where the system does not tell (the wave mapper of winmm, ALSA's `default`), it names the default. If the system put a chosen output elsewhere, the page says "This is not the chosen device".
* **Linux:** streams on a chosen device are opened with `PA_STREAM_DONT_MOVE`. When that device goes, PulseAudio and PipeWire end the stream instead of moving it to another one, and the stream reports "disconnected".
* **Input line:** "Active input: … (driver: …)" while an input is open, else "Chosen input: …". The driver is the input's own (`winmm` when WASAPI did not open it, also when the output uses WASAPI).

| While … | another input is chosen, or No Input | the input is unplugged, or moved by the system |
|---|---|---|
| monitoring | the old input is closed and the new one opened at once; monitoring stays on | silence; it is opened again when it returns. An input that only failed (a reset) is tried again 5 times, every 2 s |
| recording | the recording ends, the take is kept, the status line says that the input was changed. It does not continue on the new input. A monitored track then hears the new input | the recording ends, the take is kept, the status line gives the reason. Nothing from another microphone is recorded |

Changing the output, sample rate or buffer size also ends a recording, with the reason. These rules are in `yamaar-app` and therefore the same on every system.

## Reset, sleep and a changed format

* **Windows outputs.** Windows ends a stream when its device is reset, its format is changed, the computer slept or the audio service restarted. The audio thread then waits while the control thread opens the same device again (every 0.2 s), and the transport goes on; the sound pauses for that time. A chosen device that is not listed for 1.5 s, or is listed but does not open for 8 s, is an error; no other device takes its place. After 12 s the stream gives up in any case.
* **Windows inputs** are not reopened under a running recording: it ends with the reason. A monitored input is opened again by the application.
* **macOS.** An output queue that is started but asks for no audio for 2 s (or twice its buffer, if that is longer) is reported as an error. The application then opens a new stream, as after any other error. An input that delivers nothing for 2 s ends with an error too.
* **Linux.** A server that takes or gives nothing for 5 s is an error.

## Linux services

1. A sound server is asked first through `libpulse` (PipeWire answers the same protocol). Monitors of outputs are not inputs.
2. ALSA devices follow, one entry per card and device number, except on cards the server or JACK uses. HDMI sockets of a card the server manages are reached by its profile in the system's sound settings.
3. A running JACK server's devices come last (a client with physical ports; `system` with jackd). JACK's rate and buffer size are the only ones offered. PipeWire's own JACK library is not used: it would list the same devices again.

`Default Output` is the server's default, else JACK's first device, else ALSA's `default`. Nothing is started, and a missing library only means that its service is not used. A server that hangs costs one wait of 0.8 s every 15 s; its last list stays and nothing is opened until it answers.

## Identity

| Id | Stable because |
|---|---|
| `coreaudio:<UID>` | CoreAudio keeps the device UID |
| `winmm:ep:<endpoint id>` | Windows keeps the endpoint id. The same id is used for WASAPI and winmm (its winmm number is looked up when it is opened) |
| `pulse:<sink or source name>` | made by the server from the bus address or serial number. Two equal interfaces without serial numbers are told apart by the server in plugging order |
| `jack:<client>` | the client's name |
| `alsa-usb:<vendor>:<product>:<serial>,DEV=<n>` | read from the USB device. Without a serial number, or when two units have the same one, it is `…@<port>`: such a unit has to stay on its USB port |
| `plughw:CARD=<id>,DEV=<n>` | ALSA's id of a card that is not on USB |

Ids saved by earlier versions are translated by the back-end: `default` and `winmm:default`; a winmm number means the device that has it now; an ALSA name means the same card and device, also when a sound server lists it now.

## Choosing and saving

`audio-device.json` in the settings folder: `output`, `outputName`, `input`, `inputName`, `sampleRate`, `bufferSize`, `recordOffset`. The names only say which device is missing.

* An output is checked before it is opened (connected, rate, buffer size). If it cannot be opened, the previous setup is opened again and nothing is saved. Rate and buffer size a new device does not accept go back to the defaults.
* An input is checked against the current rate where the system can be asked. Choosing it does not touch the playing stream. A new sample rate is checked against the chosen input too, and refused with the reason if the input does not accept it. A saved rate the input refuses is reported on the page; the input is not opened at it.
* If a saved output is missing, the default plays, and the status bar and the Audio page say so by name. A missing input is never replaced. If several things are wrong (output missing, input missing, rate not accepted), all are named. Both devices come back by themselves when the device returns, unless something else was chosen.

## Refresh and safety

Devices are listed again every 1.5 s and by **Refresh device list**. Listing, capability questions, opening and closing happen on the control thread, never on an audio thread. The periodic look asks for capabilities (which opens a device on ALSA) only when the list changed or the last answer was an error. A stream that fails reports an error; the control thread closes it and opens a new one, and tries again every 2 s while that fails.

Closing a stream wakes its thread, so a hanging sound server or a WASAPI device that is being reopened does not block the application. winmm and ALSA have no such signal: winmm gives a device up that gives or takes nothing after 10 s, ALSA when its driver does, and closing such a stream can wait that long.

## Limits

* Windows: WASAPI in shared mode, 32-bit float; Windows converts rates and channels. **No ASIO** (excluded by licence policy) and no exclusive mode, so latency is not below the Windows mixer's (the buffer is at least 20 ms). When an output opens only through winmm (16-bit), the Driver box says `winmm`; for an input its own line does. A stream on winmm is not carried over a reset: it ends with an error and is opened again.
* macOS: the audio queue has a few buffers of latency, and the figure shown is an estimate. A bundled application needs `NSMicrophoneUsageDescription`.
* One device per direction; output is stereo; at most 32 input channels.
* Sound servers and macOS convert rates, so a rate being offered does not mean that the hardware runs at it.
* After a JACK server ends, libjack2 (read and tested: 1.9.21) deletes every client of the process inside the next `jack_client_open`, without telling their owners. `jack.rs` keeps one list of its clients and closes those of a lost server itself, each once and only after its threads have ended or sleep. One client's notice counts for all. What is left: a server that ends in the few milliseconds *inside* `jack_client_open` and is back before that returns cannot be told apart from one that stayed; the older clients are then given up (a few kilobytes) and not touched.
* A JACK server that hangs without ending blocks opening and closing its devices, because libjack waits for an answer without a limit.
* The hardware id property on Windows is not documented by Microsoft; without it the adapter's name decides.

## Verification

| System | Checked | Not checked |
|---|---|---|
| Linux | Built and run. Real PulseAudio 16.1, PipeWire 1.0.5 and jackd 2 with **virtual** devices: listing, playing, recording, default change, unplug and return, a chosen microphone or output that goes while another is there (PulseAudio and PipeWire), a take recorded through the application from two microphones of different loudness, a server that stops or hangs, a sound server and JACK together (`yamaar-audio-io/tests/linux_services.rs`, `yamaar-gui-tests/tests/recording_real_server.rs`) | any sound card, USB device or HDMI output; ALSA hardware names and USB identity come from written examples |
| Windows | Type-checked for MSVC and GNU. Under **Wine 9**, through WASAPI and through winmm: listing, ids, playing and recording on every device, a tone through a loopback at six buffer sizes, a playing stream moved to another default, a device reopened after an **injected** reset, Realtek recognition with virtual devices that carry Realtek's hardware ids (`tests/windows_devices.rs`, `wasapi.rs`) | **never run on Windows**: real sleep, format change and service restart; no Realtek hardware was ever used |
| macOS | Type-checked for Apple Silicon and Intel; the reading of CoreAudio's answers and the stall watchdog are tested with stand-ins on Linux. `tests/mac_devices_native.rs` is ready to run on a Mac | **never linked or run on a Mac** |

The application's rules for changing and losing devices are tested with scripted devices (`yamaar-gui-tests/tests/audio_device_transitions.rs`), on Linux and under Wine.

What a person has to try on each system: [../testing/EXTERNAL-VERIFICATION.md](../testing/EXTERNAL-VERIFICATION.md), section 4.
