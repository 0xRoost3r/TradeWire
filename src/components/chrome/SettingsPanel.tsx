import { useEffect, useState } from "react";
import {
  getSettingsAutofill,
  injectMt5Now,
  saveSettings,
  scanMt5Instances,
  testLlmKey,
  testMcpConnection,
} from "../../lib/ipc";
import type {
  AiProviderId,
  AppSettings,
  CockpitState,
  DetectedMt5Instance,
  LlmTestResult,
  McpTestResult,
  ModeEa,
  Mt5LinkMode,
} from "../../types/strategy";

interface SettingsPanelProps {
  cockpitState: CockpitState;
  onClose: () => void;
  onSaved: (settings: AppSettings) => void;
}

function defaultFromCockpit(state: CockpitState): AppSettings {
  return {
    mt5_link_mode: "auto",
    linked_data_folder: null,
    gemini_api_key: null,
    gemini_model: state.strategy.ai_model || "gemini-4-helium",
    claude_api_key: null,
    claude_model: "claude-sonnet-4-5",
    openai_api_key: null,
    openai_model: "gpt-4.1-mini",
    custom_base_url: "http://127.0.0.1:11434/v1",
    custom_api_key: null,
    custom_model: "",
    ai_provider: state.ai_provider,
    default_mode: state.strategy.mode,
    symbol: state.strategy.symbol || "XAUUSD",
    mode_ea: state.strategy.mode_ea,
    volume: state.strategy.volume,
    multiplier: state.strategy.multiplier,
    stoploss_cents: state.strategy.stoploss,
    btc_reserve_lock: state.strategy.btc_reserve_lock,
    daily_goal_cents: state.account.daily_goal_cents,
    mcp_enabled: false,
    mcp_terminal_url: "http://127.0.0.1:22346/mcp",
    mcp_metaeditor_url: "http://127.0.0.1:22345/mcp",
    mcp_auth_token: null,
  };
}

export function SettingsPanel({
  cockpitState,
  onClose,
  onSaved,
}: SettingsPanelProps) {
  const [form, setForm] = useState<AppSettings>(() =>
    defaultFromCockpit(cockpitState)
  );
  const [apiKeySource, setApiKeySource] = useState<"saved" | "env" | "none">(
    "none"
  );
  const [modelSource, setModelSource] = useState<"saved" | "env" | "default">(
    "default"
  );
  const [instances, setInstances] = useState<DetectedMt5Instance[]>([]);
  const [activeFolder, setActiveFolder] = useState<string | null>(null);
  const [showKey, setShowKey] = useState(false);
  const [showMcpToken, setShowMcpToken] = useState(false);
  const [testingMcp, setTestingMcp] = useState(false);
  const [mcpTestResult, setMcpTestResult] = useState<McpTestResult | null>(null);
  const [saving, setSaving] = useState(false);
  const [scanning, setScanning] = useState(false);
  const [testing, setTesting] = useState(false);
  const [testResult, setTestResult] = useState<LlmTestResult | null>(null);
  const [injectMsg, setInjectMsg] = useState<string | null>(null);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);

  useEffect(() => {
    let alive = true;
    getSettingsAutofill()
      .then((data) => {
        if (!alive || !data) return;
        setForm(data.settings);
        setApiKeySource(data.api_key_source);
        setModelSource(data.model_source);
        setInstances(data.detected_instances);
        setActiveFolder(data.active_data_folder);
      })
      .catch(() => {
        // Preview mode / non-Tauri fallback keeps defaults from cockpitState
      });
    return () => {
      alive = false;
    };
  }, []);

  const update = <K extends keyof AppSettings>(key: K, val: AppSettings[K]) => {
    setForm((prev) => ({ ...prev, [key]: val }));
  };

  const handleRescan = async () => {
    setScanning(true);
    setErrorMsg(null);
    try {
      const found = await scanMt5Instances();
      setInstances(found);
      if (
        form.mt5_link_mode === "instance" &&
        !form.linked_data_folder &&
        found.length > 0
      ) {
        update("linked_data_folder", found[0].data_folder);
      }
    } catch (e) {
      setErrorMsg(String(e));
    } finally {
      setScanning(false);
    }
  };

  const handleInject = async () => {
    const target = form.linked_data_folder || activeFolder || instances[0]?.data_folder;
    if (!target) {
      setInjectMsg("Chưa chọn thư mục MT5 Data Folder.");
      return;
    }
    setInjectMsg(null);
    try {
      const msg = await injectMt5Now(target);
      setInjectMsg(msg ?? "Đã bỏ qua (chế độ preview trình duyệt).");
    } catch (e) {
      setInjectMsg(`Lỗi inject: ${String(e)}`);
    }
  };

  const handleTestKey = async () => {
    setTesting(true);
    setTestResult(null);
    const activeKey =
      form.ai_provider === "claude"
        ? (form.claude_api_key ?? "")
        : form.ai_provider === "openai"
          ? (form.openai_api_key ?? "")
          : form.ai_provider === "custom"
            ? (form.custom_api_key ?? "")
            : (form.gemini_api_key ?? "");
    const activeModel =
      form.ai_provider === "claude"
        ? form.claude_model
        : form.ai_provider === "openai"
          ? form.openai_model
          : form.ai_provider === "custom"
            ? form.custom_model
            : form.gemini_model;
    try {
      const res = await testLlmKey(
        activeKey,
        activeModel,
        form.ai_provider,
        form.ai_provider === "custom" ? form.custom_base_url : undefined
      );
      setTestResult(
        res ?? {
          ok: false,
          latency_ms: 0,
          status_code: null,
          message: "Không thể test trong chế độ preview trình duyệt.",
        }
      );
    } catch (e) {
      setTestResult({
        ok: false,
        latency_ms: 0,
        status_code: null,
        message: String(e),
      });
    } finally {
      setTesting(false);
    }
  };

  const handleTestMcp = async () => {
    setTestingMcp(true);
    setMcpTestResult(null);
    try {
      const res = await testMcpConnection(
        form.mcp_terminal_url,
        form.mcp_auth_token ?? "",
        form.symbol
      );
      setMcpTestResult(
        res ?? {
          ok: false,
          latency_ms: 0,
          server: null,
          login: null,
          connection_state: null,
          ea_chart: null,
          target_chart_has_ea: false,
          message: "Không thể test trong chế độ preview trình duyệt.",
        }
      );
    } catch (e) {
      setMcpTestResult({
        ok: false,
        latency_ms: 0,
        server: null,
        login: null,
        connection_state: null,
        ea_chart: null,
        target_chart_has_ea: false,
        message: String(e),
      });
    } finally {
      setTestingMcp(false);
    }
  };

  const handleSave = async () => {
    setSaving(true);
    setErrorMsg(null);
    try {
      const saved = await saveSettings(form);
      onSaved(saved?.settings ?? form);
      onClose();
    } catch (e) {
      setErrorMsg(String(e));
    } finally {
      setSaving(false);
    }
  };

  const sourceBadge = (src: string) =>
    src === "saved"
      ? "text-emerald-300 bg-emerald-500/15 border-emerald-500/30"
      : src === "env"
        ? "text-sky-300 bg-sky-500/15 border-sky-500/30"
        : "text-neutral-400 bg-[#151921] border-[#252C38]";

  return (
    <div
      className="fixed inset-0 z-40 bg-black/65 flex justify-end"
      role="dialog"
      aria-modal="true"
      aria-label="Cài đặt cấu hình TradeWire"
      onClick={onClose}
    >
      <div
        className="fluent-acrylic border-l border-white/10 w-[420px] max-w-full h-full flex flex-col shadow-2xl"
        onClick={(e) => e.stopPropagation()}
      >
        {/* Header */}
        <div className="px-3.5 py-2.5 border-b border-[#1F242D] flex items-center justify-between shrink-0">
          <div>
            <div className="text-xs font-semibold text-neutral-100">
              Cài đặt & Liên kết MT5
            </div>
            <div className="text-[10px] text-neutral-500">
              Tự động điền từ SQLite, ENV và các instance đang chạy
            </div>
          </div>
          <button
            type="button"
            onClick={onClose}
            className="text-[10.5px] px-2 py-1 rounded border border-[#252C38] text-neutral-300 hover:bg-[#1A1F29] cursor-pointer"
          >
            Đóng
          </button>
        </div>

        {/* Scrollable body */}
        <div className="overflow-y-auto p-3 space-y-3 text-[11px]">
          {errorMsg && (
            <div className="rounded border border-red-500/40 bg-red-500/10 text-red-300 px-2.5 py-1.5 text-[10.5px]">
              {errorMsg}
            </div>
          )}

          {/* 1. MT5 Instance Link */}
          <section className="panel rounded-lg p-2.5 space-y-2">
            <div className="flex items-center justify-between">
              <span className="text-[10px] uppercase tracking-wider text-neutral-400">
                1. MT5 Instance Link
              </span>
              <div className="flex items-center gap-1">
                <button
                  type="button"
                  onClick={handleRescan}
                  disabled={scanning}
                  className="text-[10px] px-1.5 py-0.5 rounded border border-[#252C38] bg-[#151921] text-neutral-300 hover:bg-[#1F2633] disabled:opacity-50 cursor-pointer"
                >
                  {scanning ? "Đang quét..." : "Quét lại"}
                </button>
                <button
                  type="button"
                  onClick={handleInject}
                  className="text-[10px] px-1.5 py-0.5 rounded border border-emerald-500/35 bg-emerald-500/10 text-emerald-300 hover:bg-emerald-500/20 cursor-pointer"
                >
                  Inject
                </button>
              </div>
            </div>

            <div className="grid grid-cols-3 gap-1">
              {(["auto", "instance", "manual"] as Mt5LinkMode[]).map((m) => (
                <button
                  key={m}
                  type="button"
                  onClick={() => update("mt5_link_mode", m)}
                  className={`py-1 rounded text-[10.5px] font-medium border cursor-pointer transition ${
                    form.mt5_link_mode === m
                      ? "border-emerald-500/50 bg-emerald-500/15 text-emerald-300"
                      : "border-[#232934] bg-[#151921] text-neutral-400 hover:text-neutral-200"
                  }`}
                >
                  {m === "auto"
                    ? "Auto"
                    : m === "instance"
                      ? "Pin Instance"
                      : "Manual Path"}
                </button>
              ))}
            </div>

            {instances.length > 0 ? (
              <div className="space-y-1">
                {instances.map((inst) => {
                  const selected =
                    form.linked_data_folder === inst.data_folder ||
                    (!form.linked_data_folder && activeFolder === inst.data_folder);
                  return (
                    <button
                      key={`${inst.pid}-${inst.data_folder}`}
                      type="button"
                      onClick={() => {
                        update("mt5_link_mode", "instance");
                        update("linked_data_folder", inst.data_folder);
                      }}
                      className={`w-full text-left rounded px-2 py-1.5 border transition cursor-pointer ${
                        selected
                          ? "border-emerald-500/45 bg-emerald-500/10"
                          : "border-[#1B2029] bg-[#0D1015] hover:border-[#2A313E]"
                      }`}
                    >
                      <div className="flex items-center justify-between gap-2">
                        <span className="font-mono-num text-[10.5px] text-neutral-200">
                          PID {inst.pid}
                        </span>
                        <span className="flex items-center gap-1">
                          <span
                            className={`text-[9px] font-bold px-1 rounded border ${
                              inst.portable
                                ? "text-amber-300 bg-amber-500/15 border-amber-500/30"
                                : "text-sky-300 bg-sky-500/15 border-sky-500/30"
                            }`}
                          >
                            {inst.portable ? "PORTABLE" : "STD"}
                          </span>
                          {inst.has_state_json && (
                            <span className="text-[9px] text-emerald-400">● state</span>
                          )}
                        </span>
                      </div>
                      <div className="text-[9.5px] font-mono-num text-neutral-400 truncate mt-0.5">
                        {inst.data_folder}
                      </div>
                    </button>
                  );
                })}
              </div>
            ) : (
              <div className="text-[10.5px] text-neutral-500 bg-[#0D1015] border border-[#1B2029] rounded px-2 py-1.5">
                Chưa phát hiện terminal64.exe đang chạy.
              </div>
            )}

            {(form.mt5_link_mode === "manual" ||
              form.mt5_link_mode === "instance") && (
              <label className="block space-y-1">
                <span className="text-[10px] text-neutral-400">
                  MT5 Data Folder
                </span>
                <input
                  type="text"
                  value={form.linked_data_folder ?? ""}
                  onChange={(e) => update("linked_data_folder", e.target.value)}
                  placeholder="C:\Users\...\MetaQuotes\Terminal\<hash>"
                  className="w-full rounded bg-[#0D1015] border border-[#232934] px-2 py-1 text-[10.5px] font-mono-num text-neutral-200 outline-none focus:border-emerald-500/50"
                />
              </label>
            )}

            {injectMsg && (
              <div className="text-[10px] text-emerald-300 bg-emerald-500/10 border border-emerald-500/25 rounded px-2 py-1">
                {injectMsg}
              </div>
            )}
          </section>

          {/* 2. LLM / API Key */}
          <section className="panel rounded-lg p-2.5 space-y-2">
            <div className="flex items-center justify-between">
              <span className="text-[10px] uppercase tracking-wider text-neutral-400">
                2. LLM API Key & Model
              </span>
              <span
                className={`text-[9px] font-bold uppercase px-1.5 py-0.5 rounded border ${sourceBadge(apiKeySource)}`}
              >
                KEY: {apiKeySource}
              </span>
            </div>

            <div className="grid grid-cols-4 gap-1 bg-[#14151A] p-0.5 rounded-md border border-white/6">
              {(
                [
                  { id: "claude", label: "Claude" },
                  { id: "openai", label: "OpenAI" },
                  { id: "gemini", label: "Gemini" },
                  { id: "custom", label: "AIProvider" },
                ] as { id: AiProviderId; label: string }[]
              ).map((p) => (
                <button
                  key={p.id}
                  type="button"
                  onClick={() => update("ai_provider", p.id)}
                  className={`py-1 rounded text-[10px] font-medium cursor-pointer transition ${
                    form.ai_provider === p.id
                      ? "bg-white/12 text-white font-semibold"
                      : "text-zinc-400 hover:text-zinc-200"
                  }`}
                >
                  {p.label}
                </button>
              ))}
            </div>

            {form.ai_provider === "custom" && (
              <label className="block space-y-0.5">
                <span className="text-[10px] text-zinc-400">
                  Custom Base URL (OpenAI-compatible)
                </span>
                <input
                  type="text"
                  value={form.custom_base_url}
                  onChange={(e) => update("custom_base_url", e.target.value)}
                  placeholder="https://openrouter.ai/api/v1 hoặc http://127.0.0.1:11434/v1"
                  className="w-full rounded bg-[#14151A] border border-white/10 px-2 py-1 text-[10.5px] font-mono-num text-zinc-100 outline-none focus:border-white/30"
                />
              </label>
            )}

            <label className="block space-y-1">
              <div className="flex items-center justify-between">
                <span className="text-[10px] text-zinc-400">
                  {form.ai_provider === "claude"
                    ? "ANTHROPIC_API_KEY"
                    : form.ai_provider === "openai"
                      ? "OPENAI_API_KEY"
                      : form.ai_provider === "custom"
                        ? "CUSTOM_AI_API_KEY (tùy chọn nếu local)"
                        : "GEMINI_API_KEY"}
                </span>
                <div className="flex items-center gap-2">
                  <button
                    type="button"
                    onClick={() => setShowKey((v) => !v)}
                    className="text-[9.5px] text-zinc-400 hover:text-zinc-200 cursor-pointer"
                  >
                    {showKey ? "Ẩn" : "Hiện"}
                  </button>
                  {(form.ai_provider === "claude"
                    ? form.claude_api_key
                    : form.ai_provider === "openai"
                      ? form.openai_api_key
                      : form.ai_provider === "custom"
                        ? form.custom_api_key
                        : form.gemini_api_key) && (
                    <button
                      type="button"
                      onClick={() => {
                        if (form.ai_provider === "claude") update("claude_api_key", null);
                        else if (form.ai_provider === "openai") update("openai_api_key", null);
                        else if (form.ai_provider === "custom") update("custom_api_key", null);
                        else {
                          update("gemini_api_key", null);
                          setApiKeySource("none");
                        }
                      }}
                      className="text-[9.5px] text-red-400 hover:text-red-300 cursor-pointer"
                    >
                      Xóa
                    </button>
                  )}
                </div>
              </div>
              <input
                type={showKey ? "text" : "password"}
                value={
                  form.ai_provider === "claude"
                    ? (form.claude_api_key ?? "")
                    : form.ai_provider === "openai"
                      ? (form.openai_api_key ?? "")
                      : form.ai_provider === "custom"
                        ? (form.custom_api_key ?? "")
                        : (form.gemini_api_key ?? "")
                }
                onChange={(e) => {
                  if (form.ai_provider === "claude") update("claude_api_key", e.target.value);
                  else if (form.ai_provider === "openai") update("openai_api_key", e.target.value);
                  else if (form.ai_provider === "custom") update("custom_api_key", e.target.value);
                  else update("gemini_api_key", e.target.value);
                }}
                placeholder="Nhập API Key..."
                autoComplete="off"
                className="w-full rounded bg-[#14151A] border border-white/10 px-2 py-1 text-[10.5px] font-mono-num text-zinc-100 outline-none focus:border-white/30"
              />
            </label>

            <div className="flex items-end gap-1.5">
              <label className="flex-1 space-y-1">
                <div className="flex items-center justify-between">
                  <span className="text-[10px] text-zinc-400">Model</span>
                  <span className="text-[9px] font-mono-num text-zinc-500">
                    {form.ai_provider === "gemini" ? modelSource : form.ai_provider}
                  </span>
                </div>
                <input
                  type="text"
                  value={
                    form.ai_provider === "claude"
                      ? form.claude_model
                      : form.ai_provider === "openai"
                        ? form.openai_model
                        : form.ai_provider === "custom"
                          ? form.custom_model
                          : form.gemini_model
                  }
                  onChange={(e) => {
                    if (form.ai_provider === "claude") update("claude_model", e.target.value);
                    else if (form.ai_provider === "openai") update("openai_model", e.target.value);
                    else if (form.ai_provider === "custom") update("custom_model", e.target.value);
                    else update("gemini_model", e.target.value);
                  }}
                  placeholder={form.ai_provider === "custom" ? "vd: deepseek-chat / qwen2.5:14b" : ""}
                  className="w-full rounded bg-[#14151A] border border-white/10 px-2 py-1 text-[10.5px] font-mono-num text-zinc-100 outline-none focus:border-white/30"
                />
              </label>
              <button
                type="button"
                onClick={handleTestKey}
                disabled={testing}
                className="px-2.5 py-1 rounded border border-[#252C38] bg-[#151921] hover:bg-[#1F2633] text-[10.5px] text-neutral-200 disabled:opacity-50 cursor-pointer shrink-0"
              >
                {testing ? "Testing..." : "Test key"}
              </button>
            </div>

            {testResult && (
              <div
                className={`text-[10px] rounded px-2 py-1 border ${
                  testResult.ok
                    ? "bg-emerald-500/10 border-emerald-500/30 text-emerald-300"
                    : "bg-amber-500/10 border-amber-500/30 text-amber-300"
                }`}
              >
                {testResult.message}
                {testResult.latency_ms > 0 && (
                  <span className="font-mono-num ml-1 opacity-80">
                    ({testResult.latency_ms}ms)
                  </span>
                )}
              </div>
            )}
          </section>

          {/* 3. Trading & Guardrail Defaults */}
          <section className="panel rounded-lg p-2.5 space-y-2">
            <span className="text-[10px] uppercase tracking-wider text-neutral-400">
              3. Thuộc tính mặc định & Guardrails
            </span>
            <div className="grid grid-cols-2 gap-2">
              <label className="space-y-0.5">
                <span className="text-[10px] text-neutral-400">Symbol</span>
                <input
                  type="text"
                  value={form.symbol}
                  onChange={(e) => update("symbol", e.target.value)}
                  className="w-full rounded bg-[#0D1015] border border-[#232934] px-2 py-1 font-mono-num text-[10.5px] text-neutral-200 outline-none focus:border-emerald-500/50"
                />
              </label>

              <label className="space-y-0.5">
                <span className="text-[10px] text-neutral-400">Mode EA</span>
                <select
                  value={form.mode_ea}
                  onChange={(e) => update("mode_ea", e.target.value as ModeEa)}
                  className="w-full rounded bg-[#0D1015] border border-[#232934] px-2 py-1 font-mono-num text-[10.5px] text-neutral-200 outline-none focus:border-emerald-500/50"
                >
                  <option value="am">am</option>
                  <option value="duong">duong</option>
                </select>
              </label>

              <label className="space-y-0.5">
                <span className="text-[10px] text-neutral-400">
                  Volume [0.01–0.10]
                </span>
                <input
                  type="number"
                  step="0.01"
                  min="0.01"
                  max="0.10"
                  value={form.volume}
                  onChange={(e) =>
                    update("volume", parseFloat(e.target.value) || 0.02)
                  }
                  className="w-full rounded bg-[#0D1015] border border-[#232934] px-2 py-1 font-mono-num text-[10.5px] text-neutral-200 outline-none focus:border-emerald-500/50"
                />
              </label>

              <label className="space-y-0.5">
                <span className="text-[10px] text-neutral-400">
                  Multiplier [1.0–2.0]
                </span>
                <input
                  type="number"
                  step="0.1"
                  min="1.0"
                  max="2.0"
                  value={form.multiplier}
                  onChange={(e) =>
                    update("multiplier", parseFloat(e.target.value) || 1.3)
                  }
                  className="w-full rounded bg-[#0D1015] border border-[#232934] px-2 py-1 font-mono-num text-[10.5px] text-neutral-200 outline-none focus:border-emerald-500/50"
                />
              </label>

              <label className="space-y-0.5">
                <span className="text-[10px] text-neutral-400">
                  Stoploss (cent)
                </span>
                <input
                  type="number"
                  step="100"
                  value={form.stoploss_cents}
                  onChange={(e) =>
                    update("stoploss_cents", parseFloat(e.target.value) || -10000)
                  }
                  className="w-full rounded bg-[#0D1015] border border-[#232934] px-2 py-1 font-mono-num text-[10.5px] text-red-300 outline-none focus:border-emerald-500/50"
                />
              </label>

              <label className="space-y-0.5">
                <span className="text-[10px] text-neutral-400">
                  BTC Lock ($)
                </span>
                <input
                  type="number"
                  step="100"
                  min="0"
                  value={form.btc_reserve_lock}
                  onChange={(e) =>
                    update("btc_reserve_lock", parseFloat(e.target.value) || 0)
                  }
                  className="w-full rounded bg-[#0D1015] border border-[#232934] px-2 py-1 font-mono-num text-[10.5px] text-amber-300 outline-none focus:border-emerald-500/50"
                />
              </label>

              <label className="space-y-0.5 col-span-2">
                <span className="text-[10px] text-neutral-400">
                  Daily Goal (cent)
                </span>
                <input
                  type="number"
                  step="10"
                  min="1"
                  value={form.daily_goal_cents}
                  onChange={(e) =>
                    update("daily_goal_cents", parseInt(e.target.value, 10) || 200)
                  }
                  className="w-full rounded bg-[#0D1015] border border-[#232934] px-2 py-1 font-mono-num text-[10.5px] text-neutral-200 outline-none focus:border-emerald-500/50"
                />
              </label>
            </div>
          </section>

          {/* 4. MT5 MCP (Live Read-Only 6-tool Allowlist) */}
          <section className="panel rounded-lg p-2.5 space-y-2">
            <div className="flex items-center justify-between">
              <span className="text-[10px] uppercase tracking-wider text-neutral-400">
                4. MT5 MCP (Read-Only)
              </span>
              <label className="flex items-center gap-1.5 text-[10px] text-neutral-300 cursor-pointer">
                <input
                  type="checkbox"
                  checked={form.mcp_enabled}
                  onChange={(e) => update("mcp_enabled", e.target.checked)}
                  className="accent-emerald-500"
                />
                <span>Bật</span>
              </label>
            </div>

            <label className="block space-y-0.5">
              <span className="text-[10px] text-neutral-400">
                Terminal MCP URL
              </span>
              <input
                type="text"
                value={form.mcp_terminal_url}
                onChange={(e) => update("mcp_terminal_url", e.target.value)}
                placeholder="http://127.0.0.1:22346/mcp"
                className="w-full rounded bg-[#0D1015] border border-[#232934] px-2 py-1 text-[10.5px] font-mono-num text-neutral-200 outline-none focus:border-emerald-500/50"
              />
            </label>

            <label className="block space-y-0.5">
              <div className="flex items-center justify-between">
                <span className="text-[10px] text-neutral-400">
                  Bearer Token
                </span>
                <div className="flex items-center gap-2">
                  <button
                    type="button"
                    onClick={() => setShowMcpToken((v) => !v)}
                    className="text-[9.5px] text-neutral-400 hover:text-neutral-200 cursor-pointer"
                  >
                    {showMcpToken ? "Ẩn" : "Hiện"}
                  </button>
                  {form.mcp_auth_token && (
                    <button
                      type="button"
                      onClick={() => update("mcp_auth_token", null)}
                      className="text-[9.5px] text-red-400 hover:text-red-300 cursor-pointer"
                    >
                      Xóa
                    </button>
                  )}
                </div>
              </div>
              <div className="flex items-center gap-1.5">
                <input
                  type={showMcpToken ? "text" : "password"}
                  value={form.mcp_auth_token ?? ""}
                  onChange={(e) => update("mcp_auth_token", e.target.value)}
                  placeholder="Bearer token từ MT5 MCP"
                  autoComplete="off"
                  className="flex-1 rounded bg-[#0D1015] border border-[#232934] px-2 py-1 text-[10.5px] font-mono-num text-neutral-200 outline-none focus:border-emerald-500/50"
                />
                <button
                  type="button"
                  onClick={handleTestMcp}
                  disabled={testingMcp}
                  className="px-2 py-1 rounded border border-[#252C38] bg-[#151921] hover:bg-[#1F2633] text-[10.5px] text-neutral-200 disabled:opacity-50 cursor-pointer shrink-0"
                >
                  {testingMcp ? "Testing..." : "Test MCP"}
                </button>
              </div>
            </label>

            {mcpTestResult && (
              <div
                className={`text-[10px] rounded px-2 py-1 border ${
                  mcpTestResult.ok
                    ? mcpTestResult.target_chart_has_ea
                      ? "bg-emerald-500/10 border-emerald-500/30 text-emerald-300"
                      : "bg-amber-500/10 border-amber-500/30 text-amber-300"
                    : "bg-red-500/10 border-red-500/30 text-red-300"
                }`}
              >
                {mcpTestResult.message}
                {mcpTestResult.latency_ms > 0 && (
                  <span className="font-mono-num ml-1 opacity-80">
                    ({mcpTestResult.latency_ms}ms)
                  </span>
                )}
              </div>
            )}
          </section>
        </div>

        {/* Footer */}
        <div className="px-3.5 py-2.5 border-t border-[#1F242D] flex items-center justify-end gap-2 bg-[#0E1116] shrink-0">
          <button
            type="button"
            onClick={onClose}
            className="text-[11px] px-3 py-1.5 rounded border border-[#252C38] text-neutral-300 hover:bg-[#1A1F29] cursor-pointer"
          >
            Hủy
          </button>
          <button
            type="button"
            disabled={saving}
            onClick={handleSave}
            className="text-[11px] font-semibold px-3 py-1.5 rounded bg-emerald-500/20 border border-emerald-500/50 text-emerald-300 hover:bg-emerald-500/30 disabled:opacity-50 cursor-pointer"
          >
            {saving ? "Đang lưu..." : "Lưu cấu hình"}
          </button>
        </div>
      </div>
    </div>
  );
}
