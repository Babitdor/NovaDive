# NovaDive 4 Roadmap

Dive 4 focuses on two major frontiers: **sub-second real-time action loops** inspired by [CMU L3 FlashCUA](https://cmu-l3.github.io/blog/2026/flashcua/) and **native Linux desktop support + public OSWorld-50 (`cua-speedrun`) benchmarking**.

---

## 1. FlashCUA-Inspired Client & Harness Speedups (Zero Custom GPUs Required)

While FlashCUA's 100 ms/turn server numbers rely on custom B300 GPU kernels (NVFP4 megakernels, DFlash2 speculative decoding, FP8 KV cache), five high-leverage techniques apply directly inside NovaDive's Rust client and planner harness across every BYOS/BYOK provider:

1. **RIL Ultra-Compact Action Grammar (`<10 tokens/turn`)**
   - Optional compact action dialect inspired by FlashCUA's Real-time Interaction Language (`«click!e12>type!"hello">key!return»` or `«click!511,413»`), supporting both UIA element IDs and screen coordinates.
   - Cuts output token volume ~4–5× compared to verbose JSON tool objects, reducing decode time on every subscription and local model while retaining strict JSON fallback for models that prefer JSON.
2. **Token-by-Token Live Streaming `type_text` & Incremental `>` Dispatch**
   - Stream characters into the focused control as soon as tokens arrive inside `type!"..."` instead of waiting for an entire essay or long prompt to finish decoding.
   - Dispatch chained actions immediately as each `>` delimiter closes, keeping window-pinned and consequential-action guards active.
3. **Elapsed-Time (`dt_ms`) Behavior Prompting**
   - Stamp exact elapsed milliseconds since the previous desktop action alongside every UIA diff and screenshot (`dt=140ms`) so fast models recognize in-progress OS/browser animations (~500–1000 ms) instead of panic-retrying clicks or double-toggling windows.
4. **Dirty-Region / Delta Crop Screenshots**
   - Reuse NovaDive's existing 48-tile local CV diff (`novadive-cursor::cv_watch`) to detect localized UI changes (popups, dropdowns, chat replies, tooltips) and send a crisp cropped patch of the changed bounding box rather than re-encoding the full window on consecutive turns.
5. **Resolution-Downscaled Ahead-of-Time Context Compaction**
   - Extend Dive 2/3's background watermarked pre-compaction to keep only the latest screenshot at full resolution while downscaling or dropping older visual frames in history (`>10×` visual token reduction on long sessions with zero turn stalls).

---

## 2. Native Linux Support (`crates/*`)

Extend the single shared Rust workspace (`windows.rs` + `macos.rs` → `+ linux.rs`) to Linux desktops (Ubuntu / X11 & Wayland):

- **`novadive-uia/src/engine/linux.rs`**: Native AT-SPI2 accessibility tree extraction, live control verification (`verify_target`), browser tab discovery, and focus/window event watching (`watcher/linux.rs`).
- **`novadive-cursor/src/{input,screenshot,clipboard,apps,panel}/linux.rs`**: Low-latency X11/Wayland pointer/keyboard injection, PipeWire/XShm fast scaled BGRA capture, clipboard support, and optional click-through overlay.
- **`novadive-app`**: Headless CLI + MCP server (`novadive mcp`, `novadive run`, `novadive uia-dump`) first, followed by desktop notch & tray integration.

---

## 3. Public OSWorld-50 (`cua-speedrun`) Benchmarking

With native Linux AT-SPI2 + X11 support in the shared Rust workspace, NovaDive can run directly inside standardized [cua-speedrun](https://cuaspeedrun.com/) **OSWorld-50** Ubuntu containers:

- Implement a lightweight `cua-speedrun` agent adapter invoking `novadive` (off-the-clock CLI/session warmup in `init.py`, strictly on-the-clock wall-time measurement per task).
- Evaluate our Pareto leaders from [MODELS.md](MODELS.md) (`opencode/deepseek-v4.1-flash-free`, `gpt-6.1-terra low`, `gpt-6-luna low`, `gemini-helium low`) and publish reproducible OSWorld-50 accuracy + median/mean wall-clock results alongside WindowsAgentArena benchmarks.
