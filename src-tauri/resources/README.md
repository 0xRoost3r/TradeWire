# MT5 Compiled Resources

Compile the MQL5 sources in `mt5/` using MetaEditor (`metaeditor64.exe`) and copy the generated binaries here before running `tauri build`:

- `TradeWire_EA.ex5` (from `mt5/Experts/TradeWire_EA.mq5`)
- `TradeWire_Overlay.ex5` (from `mt5/Indicators/TradeWire_Overlay.mq5`)
- `TradeWire.tpl` (included backup chart template)

At runtime, `src-tauri/src/mt5/injector.rs` detects running `terminal64.exe` instances, resolves their `MQL5` data folder via `origin.txt`, and copies these files into place.
