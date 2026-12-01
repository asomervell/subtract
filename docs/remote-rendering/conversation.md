# Original questions and decisions

Source: the archived Codex chat **Find minimal Ubuntu distributions**, thread
`01a22651-b061-7e80-947e-5976d085c0b6`, November 29, 2026. The relevant recent turns
were read again for this handoff. This is a selected record of the architectural
discussion, not an export of unrelated setup messages or credentials.

## How the question developed

1. Start from a smaller Ubuntu image and run the Subtract desktop remotely.
2. VNC performance disappointed at full Retina resolution. CPU scaling and
   frame caps did not solve the nested software rendering bottleneck.
3. Try a full cloud GPU desktop with hardware video streaming. The GCP T4 result
   was much smoother; the glass blur regression needed a separate workaround.
4. Retry CPU-only with blur off. It still fell well short in the changing-grid
   workload, despite additional cores and a low network RTT.
5. Ask whether the Mac's existing GPU could draw the desktop while Linux kept
   the application processes, files, and services.
6. Discuss several earlier boundaries: individual window surfaces, graphics API
   commands, and toolkit drawing/UI descriptions. No implementation followed
   before the user stopped for the day.

## User wording that defines the intent

From turn `01a229f6-30df-70a3-af60-bd0802ad5075`:

> If we had the desktop, like a "thin client" running in wasm on the local computer, could wayland stream the data required to paint the screen locally, using the local GPU, faster than it could stream the video output?

> So could you essentially build a rust client on my local Mac that id the GPU bit, ut the rest was running on the server in the cloud?

The same turn described approximately 5 ms latency. The checked-in CPU result
records approximately 6 ms RTT. Neither was instrumented input-to-display latency.

From turn `01a22a1e-e29a-7f42-93d5-dff11efe8cc1`:

> we're talking about windows not streaming video

This clarification matters: the request was to investigate locally handled
windows and rendering, not simply find another whole-desktop codec.

From turn `01a22a20-c21c-7173-82c6-f7976d5d9fc2`:

> so basically 'cause applications on linux all do their own thing we can't consistently render the screen lcoally?

The response distinguished universal display of window contents from moving
every application's drawing to the client. Existing application renderers need
supported integrations or a pixel/video fallback.

From turn `01a22a22-1f71-7c23-aab5-13d3366bf4f9`:

> RIght, yeah so I'm suggesting that 'cause cosmic is written in rust an dopen source, then using rust in webassembly in a local browse is plausible most of the time. and we'd hae to handle specific windows rendering their own thing?

The discussion proposed adapting portable toolkit/rendering pieces and handling
application rendering families. It did not establish that most applications
would work or that cosmic-comp could be compiled unchanged for a browser.

## Conclusions to carry forward

- The desired experiment is remote application execution with local GPU work.
- A cloud GPU plus Sunshine/Moonlight is a useful measured baseline, not the
  complete answer to the local-rendering proposal.
- Wayland window buffers, graphics commands, and UI descriptions are different
  split points. Say exactly which one a prototype uses.
- A Rust/wgpu receiver is plausible; a working server integration and application
  compatibility are still open engineering questions.
- Keep fonts, textures, and other resources cached where possible; batch drawing
  and avoid serial network calls in the presentation path. These were design
  ideas, not implemented optimizations.
- Rendering families are a better initial investigation unit than promising an
  adapter for every application. A hybrid fallback was discussed.
- The first proof should show real text, scrolling, and resizing, along with
  network volume, server load, and measured interaction latency.

## Other directions considered

The earlier discussion covered Screens/VNC, Sunshine/Moonlight, browser streaming
with Selkies, Amazon DCV/WorkSpaces, fractional GPU machines, GPU sharing across
containers, and managed GPU jobs. Only the checked-in results establish which
paths were tested. Selecting a different client does not by itself move Linux
application rendering onto the Mac.

The user later asked to capture this work on a branch so another Mac could review
it and attempt a build. The branch's research documents and continuation prompt
fulfill that handoff; they are not a claim that the proposed frontend exists.
