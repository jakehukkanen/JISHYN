# JISHYN User Guide

Welcome to **JISHYN**, a 64-voice polyphonic wavetable synthesizer VST3 and CLAP plugin featuring a unified `1568 × 882` (`16:9`) 3-Wing workspace (`Left Wing`: Oscillators & Noise, `Center Wing`: Dual Filters, Center Modulation Stage, Insert Shapers & Permanent `2×4` Macro/Source Dock, `Right Wing`: 3-Lane Scrollable Master FX Rack).

---

## 1. Top Header Bar
- **View Switcher (`MAIN | MATRIX | ⚙`):**
  - `MAIN`: Full 3-Wing synth chassis (Oscillators & Noise, Dual Filters, Insert 1/2, Center Stage Tabs, Permanent Macro & Source Dock, and 3-Lane `BUS A | BUS B | BUS C` FX Rack on one screen).
  - `MATRIX`: Full 32-slot interactive Modulation Matrix.
  - `⚙` (Settings) groups patch DSP controls, global display preferences and file directories. See Section 6.
    - > **Note on `0 dBFS` Headroom & `DC Blocker`:** The `~2.5 Hz` `DC Blocker` runs **after** the Master FX Rack and `MASTER` gain. Even with a `Limiter` or `Clipper` set to `0.0 dB` ceiling at the end of a bus, highpass phase-tilt on flat-topped or asymmetric waveforms can push output above `0.0 dBFS` unless `Safety Limiter` is enabled (or `DC Blocker` is disabled).
- **Presets (`< [Preset v] > INIT SAVE LOAD`):**
  - Click the preset dropdown to browse `.json` presets organized into collapsible subfolder categories.
  - `<` / `>` steps through all presets across subfolders.
  - `INIT` resets the patch; `SAVE` / `LOAD` writes or opens `.json` patch files.
- **Global Controls:** `UI SCALE` (`85%`–`200%`), `MASTER` output volume (`0.0 dB` default), and live stereo Peak/RMS meter.

---

## 2. Left Wing — Oscillators (`OSC 1` – `OSC 4`) & `NOISE`
- **Wavetables & Enable:** Toggle each oscillator with its header LED switch, and use `<` / `>` or the wavetable dropdown (spanning the header bar) to choose factory tables, `"Load .WAV..."`, or `.wav` files in your configured `Wavetables Directory` (sliced automatically into up to `256` × `2048`-sample frames). Subfolders appear as collapsible categories.
- **Pitch / Ratio & Retrig Row:** Right-click any of **`OCT`** / **`SEMI`** / **`FINE`** (or **`RATIO`**) to switch between **`Pitch (Semitones)`** and **`Ratio (FM Harmonic)`** modes, assign/adjust modulation, or reset; **`RETRIG`** sits on the right side of this row:
  - **Pitch (`Semitones`) Mode (`±48 st`):** **`OCT`** steps `±12 st`, **`SEMI`** steps `±1 st` (`Shift` = `±0.01 st`), and **`FINE`** drags `±0.01 st` (`±1 ct`). Dropping a modulation source anywhere across `[OCT | SEMI | FINE]` targets oscillator Pitch with a unified modulation bar across the 3-pill strip while animating all 3 readouts live; double-click zeroes just the clicked unit (`Cmd/Ctrl + Click` resets Pitch to `0.00 st`).
  - **Ratio (`FM Harmonic`) Mode (`0.000–32.000 ×`):** Replaces `OCT`/`SEMI`/`FINE` with **`RATIO`** (2 columns wide: left half steps whole/sub-harmonic ratios `0, 0.25, 0.5, 1..32`, right half steps fractional `0.10`, or `0.01`/`0.001` with `Shift`/`Shift+Alt`) and **`HZ`** (`±1000 Hz` skewed toward `0.1–20 Hz`, with its own right-click modulation menu).
- **Oscillator warps** run in order from slot 1 to slot 2. Choose `FM Noise` or `RM Noise` in either dropdown and turn up that slot’s amount. Enable `NOISE` and set its `LEVEL` to zero to hear the warp without mixing in the noise itself. Switching off `NOISE` bypasses both noise warp modes.
- **Audio modulation** uses the signal before level and pan. Choose `NOISE` or `OSC 1`–`OSC 4` under `Audio` in the Matrix (or from any knob’s right-click modulation menu). Keep the source enabled even when its level is zero. New routes are bipolar, so a pitch or cutoff control moves above and below its starting value.
- **Settings → Engine & Patch DSP → Noise / OSC Mod Smooth** defaults to `SMOOTH`. Choose `RAW` for sample-by-sample updates of voice controls targeted by audio sources in either engine mode. The Matrix uses the previous sample. Direct noise warps use the current sample and are unaffected by this setting.
- **Noise:** Stereo `White`, `Pink`, or `Brown` noise with `COLOR`, `STEREO`, and `LEVEL` knobs sized to match `OSC 1–4`. Per-source filter send balances and Direct Bus routing live in the **`ROUTE`** tab.

---

## 3. Center Wing — Dual Filters, Insert Shapers & Center Stage
- **Dual Multimode Filters (`FILTER 1` & `FILTER 2`):**
  - Modes: `LP`, `BP`, `HP`, `Notch`, `Peak`, `HP + Peak`, `HP + Notch`, `LP + Notch`, `LP + Peak`, `Peak + Peak`, and `Notch + Notch` (`6/12/24/36/48 dB` slopes), plus fixed `12 dB` `Bandreject`, `Scream`, `Daft`, `Comb`, and `Talk-Wah` modes (slope selector automatically locks/dims to `12 dB`), with a live post-modulation frequency response scope.
  - **Phaser +** adds the all-pass signal and **Phaser -** subtracts it, swapping peaks and notches. Sweep `CUTOFF`, raise `RES` for feedback, and use `DRIVE` and `MIX` to shape the sound. Slopes of 6, 12, 24, 36 and 48 dB select 2, 4, 6, 8 and 12 stages respectively. J-Filter offers 12, 24 and 48 dB.
  - In **Talk-Wah** mode, sweep `MOUTH` through oo, oh, ah, and ee. `SIZE` moves the lowest formant, `BRIGHT` emphasizes higher frequencies, and `MIX` blends the filtered sound with the original. Keytracking moves all three formants together. The same four controls appear in the Filter FX Unit and J-Filter.
  - Filter topology (`Serial (F1->F2)` / `Parallel (F1+F2)`), `F1 OUT BUS` / `F2 OUT BUS`, `F1/F2 MIX`, and `FEEDBACK` live in the **`ROUTE`** Center Stage tab.
- **Center Modulation Stage (`E1–4 | MS1–4 | VOICE | ROUTE`):**
  - The **`E1`–`E4`** and **`MS1`–`MS4`** tab pills are dual-purpose: **Click** to switch tabs, or **Drag** onto any knob/pill to assign modulation directly from the tab bar.
- **Side-by-Side `INS 1` & `INS 2`:**
  - Header controls: **`[INS 1]` / `[INS 2]`** LED bypass switch (greys out the card when toggled `OFF`), compact waveshaper algorithm dropdown (`Off`, `Tube`, `Mech`, `T -> M`, `M -> T`, `Sine`, `Parabolic`, `Soft Clip`, `Crush`, `Classic A/B/C`, `Diode A/B`, `Lin Fold`, `Sin Fold`, `Hard Clip`, `Half Rect`, `Full Rect`), and position selector (**`| F1`**, **`F1 | F2`**, **`| F2`**).
  - Body: Real-time waveshaper transfer curve visualizer alongside `DRIVE` and dry/wet **`MIX`** knobs.

---

## 4. Right Wing — 3-Lane Scrollable FX Rack (`BUS A | BUS B | BUS C`)
- **Three Parallel / Routable 8-Slot FX Lanes (`BUS A`, `BUS B`, `BUS C`):**
  - Each lane features a `54 px` bus header with output routing dropdown (`-> MST`, `-> B`, `-> C` for `BUS A`; `-> MST`, `-> C` for `BUS B`; `-> MST` for `BUS C`) and `30 px` `LEVEL` & `PAN` knobs, above an 8-slot always-visible scrollable stack of `200 px` variable-height FX Unit cards (`Empty` slots collapse cleanly to a slim selector strip; active FX units feature an icon-only `ON/OFF` LED button, effect selector, `STK 1..4` stacking, `↑`/`↓` slot reordering, a right-edge minimize/maximize button, live `50 Hz` pre/post visualizer scope (where applicable), and `46 px` knob grid).
  - **Minimize / Maximize FX Cards:** Click the right-edge minimize/maximize button (`−`/`□`) or **`Cmd/Ctrl + Click`** anywhere on an active FX card's header (LED, effect dropdown, or header strip — excluding `STK`, which still resets stack count to `1`) to collapse or expand its body while keeping the effect active. Holding **`Cmd`/`Ctrl`** while hovering an active FX card header highlights the header strip with an accent outline.
  - **Scroll-Wheel Protection:** After scrolling an FX lane with the mouse wheel, knobs, pills, and dropdowns ignore scroll-wheel input for `250 ms` (or until the pointer deliberately moves `≥ 2 px`) so controls sliding beneath a stationary cursor are never adjusted accidentally.
  - **Lane-to-Lane Routing:** Use the `BUS A` / `BUS B` header dropdowns to configure 6 routing topologies (defaults to **`Serial (A -> B | C)`**; `Bus C` always outputs `-> MST`):
    - **`Parallel (A | B | C)`:** All 3 lanes sum independently to Master.
    - **`Serial (A -> B | C)`:** `Bus A` feeds `Bus B`; `Bus C` runs in parallel.
    - **`Serial All (A -> B -> C)`:** Cascades all 3 lanes (`24` total serial FX slots).
    - **`A+B -> C`:** Both `Bus A` and `Bus B` sum into `Bus C`.
    - **`A -> C | B`:** `Bus A` feeds `Bus C`; `Bus B` goes direct to Master.
    - **`A | B -> C`:** `Bus A` goes to Master; `Bus B` feeds `Bus C`.
  - Filter outputs (`A+B`, `A+C`, `B+C`, `A+B+C`) and direct sends automatically guard against double-feeding when routed into a downstream serial lane.
- **Available Slot Effects:** `Empty`, `Utility` (`0%–500%` M/S `WIDTH`, `PAN`, `±60 dB` `GAIN`, floating `[Ø L]`/`[Ø R]` phase invert), `OTT`, `Distortion`, `MB Dist`, `Clipper`, `Limiter`, `Chorus`, `Flanger`, `Phaser` (use `INV` beside `POLES` to invert the wet all-pass signal here or in J-Phaser), `Delay`, `Reverb`, `Filter` (all 18 modes + `12/24/48` slopes via floating scope dropdowns), `Dispersion` (up to `128`-stage cascaded allpass bank with floating `STG` selector), and `Tube Res.` (waveguide tube resonator with note-snapping `TUNE`, `MAIN | LFO` tabs, and independent `FILTER` and `DIRTY LFO` LED switches):
  - **Talk-Wah and J-TalkWah** share six knobs. Try a saw wave and modulate `MOUTH` slowly. Use `SIZE` to move the first peak, `SHIFT` to transpose all three peaks by up to an octave, and `PEAK` to adjust their sharpness. `DRIVE` saturates the input, `BRIGHT` tilts the output toward treble, and `MIX` blends in the dry signal. Raise `STK` from 1 to 4 for deeper notches.
  - **`Flanger` (`MAIN` & `MOD`):** Cubic Hermite interpolated stereo short-delay (`0.1–15 ms`) jet/comb flanger with `MAIN` (`RATE` `0.02–15 Hz`, `DEPTH`, `DELAY`, `MIX`) and `MOD` (`FEEDBK` `-99%..+99%` bipolar hollow vs. resonant comb feedback, `PHASE` `0°–180°` L/R LFO offset, `LOW CUT`, `TONE`), plus a live L/R comb response & LFO phase orbit scope.
  - **`Distortion`:** Selectable via floating scope dropdown (`Tube`, `Mech`, `Sine`, `Crush`, `Classic A/B/C`, `Diode A/B`, `Linear Fold`, `Sine Fold`, `Hard Clip`, `Half Rect`, `Full Rect`), with `BIAS` (`-100%..+100%` DC-compensated symmetry shift), `DRIVE`, `TONE`, and `MIX`, plus a live transfer-curve visualizer.
  - **`MB Dist` (3-Band Multiband Distortion):** Phase-aligned `LR4` 3-band crossover (`LOW` / `MID` / `HIGH`) with upper-crossover allpass compensation for flat unity summing when dry/bypassed. Each band's algorithm dropdown (`Lin Fold` / `Sin Fold` short labels alongside `Tube`, `Mech`, `Sine`, `Crush`, `Classic A/B/C`, `Diode A/B`, `Hard Clip`, `Half Rect`, `Full Rect`) and solo pill `[S]` sit at the top-left/center/right of the scope: click a band's dropdown or its shaded region on the scope to open that band's knobs (`DRIVE`, `BIAS`, `LEVEL` `-24..+12 dB`, `MIX`) and `[ON]` bypass toggle (stacked below `[XOV]` on the left of the knobs). Plain-clicking `[S]` solos that band exclusively (or un-solos if it is the sole soloed band); hold **`Shift + Click`** on `[S]` to solo multiple bands. Click `[XOV]` to view global controls (`LOW XOV` `40–1000 Hz`, `HIGH XOV` `500–16000 Hz`, `OUT GN` `-18..+18 dB`, `MIX`), or drag the vertical crossover markers directly on the scope (displays a live Hz tooltip while holding/dragging; double-click to reset).
  - **`Limiter` (`MAIN` & `ADV`)** — At `0.0 ms`, the 4× safety clipper catches the transient tip while gain falls. Raise `LOOKAHD` (default `0.3 ms`) to shorten that clipping. At `1.0–3.0 ms`, a finite S-curve reaches full gain reduction as the delayed peak arrives. On `MAIN`, set `GAIN` (`0..+24 dB`), `CEIL` (`-18..0 dB`, default `0.0 dB`) and `MIX`. Enable `TRUE PEAK` (off by default) for 4× intersample detection or toggle `DC BLOCK` (on by default) to filter input offset. On `ADV`, adjust `RELEASE` (`10–500 ms`), `KNEE` (hard by default to soft saturation) and `LINK` (dual mono to stereo linked). `PUNCH` (default `0%`) extends transient clipping at short lookahead. Its effect fades to zero by `1.0 ms` and is disabled in True Peak mode.
- **SPECTRAL → Color** maps incoming audio to a scale. Drag LO and HI on the spectrum to limit the processed range and THR to set the gate. Choose a key and scale or use MIDI Live to follow held notes. Latch keeps the last chord until the next one starts.
- Select **EDIT** to open J-COLOR. Left-click a piano key to activate it or right-click to suppress it. Click again to return it to remapping. Save voicings under **SCALE → User → + Save Current…** to reuse them in standalone J-COLOR. Drag modulation sources from below the editor to the knobs or LO, HI and SHFT readouts. Press Escape or click outside to close.
- **FX Unit tabs** share one rounded bar. Select a segment such as `TANK` in Reverb or `ADV` in Limiter to change which controls are visible. Parameters on every page remain active and modulatable.

---

## 5. Permanent Macro & Source Dock, Center Stage Tabs & MPE
- **Permanent `2×4` Macro & Performance Source Dock:** Always visible at bottom-center: houses a vertical column of performance source pills (`VEL`, `KEY`, `MW`, `AT`, `SLD`) on the left alongside all 8 renameable **`M1`–`M8`** macro cards (with draggable badge, editable name textbox, knob, and readout).
  - **Drag** `E1`–`E4` / `MS1`–`MS4` directly from the Center Stage tab strip, or `VEL`–`SLD` / `M1`–`M8` from the dock onto any knob, pill, or FX Unit control on the right to assign modulation.
  - **Click** `E1`–`E4` or `MS1`–`MS4` to jump directly to its editor in the Center Stage.
  - **Collar Handle:** Hover/drag the radial modulation arc around a knob to adjust depth.
  - **Right-Click** any modulated control to open a quick menu to **Bypass (`ON`/`BYP`)**, toggle **Polarity (`UNI`/`BIP`)**, or **Remove (`×`)** each routing.
- **`VOICE` Center Tab & MPE:**
  - `OSCILLATOR PAN & KEYTRACK` (4 side-by-side `OSC 1`–`OSC 4` columns for `PAN` and `KT`) + `VOICING, MPE & FILTER KEYTRACKING` (stacked **`MODE`** / **`PB RANGE`**, stacked **`[• MPE]`** / **`MPE PB`** `1–96 st` [default `48 st`], alongside `GLIDE`, `F1 KT`, `F2 KT`).
  - When **`MPE`** is enabled, Master `Ch 1` broadcasts global bend (`±PB RANGE`), `CC 1`, and pressure, while Member Channels `Ch 2–16` route per-note Pitch Bend (`±MPE PB`), Pressure (`AT`), and `CC 74` Slide (`SLD`) exclusively to each active voice with `1.5 ms` smoothing (alongside CLAP/VST3 `PolyPressure`, `PolyTuning`, and `PolyBrightness`).
- **`E1`–`E4` / `MS1`–`MS4` Center Stage Tabs (`MODSEQ` & `LFO`):**
  - **`MODSEQ` (Performer) Mode:**
    - **Left-Drag on Grid:** Stamps the selected `2×9` palette shape at the cursor's vertical depth.
    - **Right-Click a Palette Tile:** Fills the entire sequence with that shape (`FILL` fills with the currently highlighted tile; `FILL` and `CLEAR` sit beneath the palette).
    - **`Opt/Alt + Left-Drag` or `Right-Drag` (Vertical on a Step):** Adjusts that step's curve **tension** (`-1.0..=1.0`, warping its timing/concavity).
    - **`Shift + Left-Drag` (Vertical on a Step):** Adjusts the step's **end level** (linear ramp from start level to end level).
  - **`LFO` (MSEG) Mode:**
    - **Drag Breakpoint Nodes:** Move nodes (`Shift` or `SNAP` snaps `X` to `1/16` and `Y` to `1/8`). Preset bar and `RESET CURVE` sit in the lower-left control strip.
    - **Double-Click:** Add a new breakpoint node on empty canvas, or delete an interior node.
    - **Drag Midpoint Handle / `Opt/Alt + Left-Drag` / `Right-Drag`:** Bend the enclosing segment's curve **tension**.
  - **`E1`–`E4`:** Edit ADSR envelopes with live curve preview and numeric readouts.
- **`ROUTE` Center Tab:** Per-source Filter Send balance (`F1 <-> F2`, automatically dimmed with an explanatory hover tooltip when Direct Bus routing is active) and 4-way per-source `DIRECT` sends (`Off | Bus A | Bus B | Bus C`), `FILTER MODE`, `F1 OUT BUS` / `F2 OUT BUS`, `F1/F2 MIX`, and `FEEDBACK`.

---

## 6. Settings & Configuration Persistence
- **Engine & Patch DSP** saves Engine Quality (`Dirty` or `Clean`), DC Blocker, Safety Limiter and MODSEQ Swing with the preset and DAW project.
- **Interface & Display** lets you scroll through themes, show the oscillator WT scope tab and choose percentage or dB readouts independently for filter drive and oscillator warp drive.
- **File Directories** points the preset, wavetable and impulse browsers to your content. When you first open the JISHYN editor, it creates missing folders under `~/Documents/JISHYN` (`%USERPROFILE%\Documents\JISHYN` on Windows). Existing custom paths stay in place.
  - **Presets Directory** defaults to `Presets` for JSON patches.
  - **Wavetables Directory** defaults to `Wavetables` for WAV tables.
  - **Impulses Directory** defaults to `Impulses` for WAV impulse responses. J-Convolution uses this path unless it has its own override.
  - **Browse...** selects a folder. **Clear** keeps it unset across restarts. **Reset to Defaults** restores all three default paths and recreates missing folders without moving or deleting files. **Rescan Directories** refreshes the browsers after you add files.
- Global display preferences, UI scale and paths are saved automatically to:
  - **macOS:** `~/Library/Application Support/jishyn/config.json`
  - **Windows:** `%APPDATA%\jishyn\config.json`
  - **Linux:** `~/.config/jishyn/config.json`
- Custom `.json` themes placed in `<config_dir>/themes/` are scanned on startup and via `Rescan Directories` in the Settings view.
- **Experimental (`MODSEQ SWING`):** Disabled by default for straight step modulation. When enabled in Settings, applies alternating step-phase tension warping (`-0.4 / 0.0 / ...`) to `MODSEQ` sequences and preserves per-step tension when stamping.

---

## 7. Mouse & Keyboard Shortcuts
- **Double-Click / `Cmd+Click` / `Ctrl+Click`:** Reset knob or pill to default (`Cmd/Ctrl + Click` on an active FX card header toggles minimize/maximize instead, except on `STK` which still resets to `1`).
- **`Shift + Drag`:** Fine precision adjustment.
- **`Opt/Alt + Drag` (Oscillator `PITCH`):** Step by octaves (`±12.00 st`).
- **`Shift + Right-Click` (Modulated control):** Quick-remove primary modulation slot.
- **Mouse Wheel over Dropdowns:** Step through options without opening the popup.

## 8. Parametric EQ and J-EQ

In the FX rack, choose **FILTER / EQ → Parametric EQ**. Double-click the small response graph or click **EDIT** to open the workstation. Drag a source from the dock below it onto **FREQ**, **GAIN** or **Q** in the selected band’s control deck or the **BANDS** drawer. The rack and workstation share **SCALE**, output **GAIN** and **MIX**. These three controls also support host automation. Press Escape to return to the rack.

Double-click the graph to add a band. Hold the second click to drag it immediately. Below 40 Hz you get a low cut, from 40 Hz a low shelf, from 80 Hz a bell, from 5 kHz a high shelf and from 10 kHz a high cut. Cuts start at zero gain. Drag a node to change frequency and gain. Use the wheel or Alt-drag for Q and hold Shift for fine adjustment. For shapes without gain, vertical dragging changes Q.

Choose **L** or **R** for left or right placement, or **M** or **S** for mid or side. The header then shows the corresponding channel pair. Focus a channel to dim the others and add new bands on that channel. **ALL** restores the full view and adds stereo bands.

Right-click a node or click the red × to delete it. Select a node to change shape, slope or stereo placement in the deck below the graph. **S** auditions the band. Double-click the node to bypass it or press Delete or Backspace to remove it. **BANDS** opens the list of up to 16 bands. Use the numbered tabs to switch between groups of four. Select a numbered badge to edit that band in the strip below the graph.

**SCALE** multiplies band gains. Negative values reverse boosts and cuts. **OUT GAIN** trims the wet signal before **MIX** blends it with the dry signal. **LIN PHASE** delays both paths by 2,048 samples. **ZERO LAT** removes that delay. The footer shows the latency reported to the host. In J-EQ, **BYPASS** beside the latency readout lights up when processing is bypassed.

**PRE** and **POST** show the input and output spectra. **PEAK** holds output peaks and **FREEZE** pauses the display. The footer menus set the spectral tilt (default 3 dB per octave) and graph range (default ±30 dB, up to ±60 dB).

## 9. Comp and J-COMP

Choose **Comp** under **DYNAMICS**. Click **EDIT** or double-click the preview to open the full curve and level history. Start with **4:1** for compression, or drag the curve to set how input levels map to output levels. **RESET** restores a straight line. The floor belongs to the curve. **Default Curve Floor** in Settings applies to new curves.

**COMP** follows the detector envelope. **ATK** and **REL** control its response, **RMS** blends peak and averaged detection, and **LINK** couples the channels. **LOOK** adds up to 10 ms of lookahead and supports automation. **SHP** shapes individual samples with zero reported latency. Choose **ASYM** to edit the negative and positive halves separately. **MIRROR** copies the positive half to the negative half.

In J-COMP, route a mono or stereo key signal to the auxiliary input and enable **EXT SC** to duck the main input. Use **SC LISTEN** to audition the detector while adjusting **SC GAIN**, the filter and **SC FREQ**.
