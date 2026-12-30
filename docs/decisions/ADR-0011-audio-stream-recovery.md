# ADR-0011: Audio stream recovery policy

Status: Accepted (Campaign 7).

## Context
The project's engine owns the audio stream while a project is open. A driver error (device unplugged, driver reset) ends the
stream; the shell closes it and opens a new one. Two defects were found by simulated tests:
1. A device that stayed LISTED but refused to open (busy, asleep) was never tried again unless the device list changed.
2. After a failed reopen the shell restarted only the notes-only stream, so the PROJECT's engine did not come back when the
   device returned.

## Decision
- The shell remembers whether the last attempt was for the open project (`stream_wants_engine`) and when the next attempt is due
  (`stream_retry_at`, 2 s after a failed open; `StudioShell::set_stream_retry` shortens it for tests).
- Every frame, if no stream runs and the retry is due, the shell closes what is left and opens a new stream, with the project's
  engine whenever a project is open.
- A reopened stream is a NEW engine: it starts stopped at the beginning, the transport shows that, held live notes are not
  carried over, and nothing of the dead stream is heard.
- The project and its undo history are never touched by a device event; editing continues while there is no stream.
- The user is told in the status line ("Audio device error: ... The audio stream was reopened / could not be reopened").

## Verification limits
Tested with the manual backend and injected errors (simulated). No real USB / PCI device was unplugged in this campaign.

## Later addition
A WASAPI output whose device is still there (reset, sleep, changed format, restarted service) is reopened under the running
engine, so this policy applies only when that fails. An input that is lost or changed ends the recording. See
[AUDIO-DEVICES.md](../architecture/AUDIO-DEVICES.md).

## Current verified behaviour
Implemented in `yamaar-app/src/gui/studio_shell/devices.rs` (`drive_devices`, `start_stream`); verified by
`device_loss_with_a_project_open_while_playing_keeps_the_project_and_recovers` and
`a_listed_device_that_refuses_to_open_is_retried_and_the_project_engine_returns` in `yamaar-gui-tests/tests/audio_midi_devices.rs`.
