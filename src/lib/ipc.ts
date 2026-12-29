import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AiProviderId,
  AppSettings,
  CockpitState,
  DetectedMt5Instance,
  LlmTestResult,
  McpTestResult,
  OperatingMode,
  SettingsAutoFill,
  StrategyContract,
  TradeActionResult,
} from "../types/strategy";

function isTauriRuntime(): boolean {
  return (
    typeof window !== "undefined" &&
    "__TAURI_INTERNALS__" in (window as unknown as Record<string, unknown>)
  );
}

export async function getCockpitState(): Promise<CockpitState | null> {
  if (!isTauriRuntime()) return null;
  return invoke<CockpitState>("get_cockpit_state");
}

export async function triggerCompose(
  reason = "MANUAL"
): Promise<StrategyContract | null> {
  if (!isTauriRuntime()) return null;
  return invoke<StrategyContract>("compose_strategy", { reason });
}

export async function setOperatingMode(
  mode: OperatingMode
): Promise<StrategyContract | null> {
  if (!isTauriRuntime()) return null;
  return invoke<StrategyContract>("set_mode", { mode });
}

export async function triggerHoldGrid(): Promise<StrategyContract | null> {
  if (!isTauriRuntime()) return null;
  return invoke<StrategyContract>("hold_grid");
}

export async function approveProposal(): Promise<
  StrategyContract | CockpitState | null
> {
  if (!isTauriRuntime()) return null;
  return invoke<StrategyContract | CockpitState | null>("approve_proposal");
}

export async function rejectProposal(): Promise<CockpitState | null> {
  if (!isTauriRuntime()) return null;
  return invoke<CockpitState | null>("reject_proposal");
}

export async function setAiProvider(provider: AiProviderId): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke("set_ai_provider", { provider });
}

export async function toggleAlwaysOnTop(pinned: boolean): Promise<void> {
  if (!isTauriRuntime()) return;
  await invoke("set_always_on_top", { pinned });
}

export async function onCockpitStateUpdate(
  handler: (state: CockpitState) => void
): Promise<UnlistenFn> {
  if (!isTauriRuntime()) {
    return () => {};
  }
  return listen<CockpitState>("tradewire://state", (event) => {
    handler(event.payload);
  });
}

export async function onAiThinking(
  handler: (text: string) => void
): Promise<UnlistenFn> {
  if (!isTauriRuntime()) {
    return () => {};
  }
  return listen<string>("tradewire://ai_thinking", (event) => {
    handler(event.payload);
  });
}

export async function getSettingsAutofill(): Promise<SettingsAutoFill | null> {
  if (!isTauriRuntime()) return null;
  return invoke<SettingsAutoFill>("get_settings_autofill");
}

export async function scanMt5Instances(): Promise<DetectedMt5Instance[]> {
  if (!isTauriRuntime()) return [];
  return invoke<DetectedMt5Instance[]>("scan_mt5_instances");
}

export async function saveSettings(
  settings: AppSettings
): Promise<SettingsAutoFill | null> {
  if (!isTauriRuntime()) return null;
  return invoke<SettingsAutoFill>("save_settings", { settings });
}

export async function testLlmKey(
  apiKey: string,
  model: string,
  provider: AiProviderId = "gemini",
  baseUrl?: string
): Promise<LlmTestResult | null> {
  if (!isTauriRuntime()) return null;
  return invoke<LlmTestResult>("test_llm_key", {
    apiKey,
    model,
    provider,
    baseUrl,
  });
}

export async function injectMt5Now(dataFolder: string): Promise<string | null> {
  if (!isTauriRuntime()) return null;
  return invoke<string>("inject_mt5_now", { dataFolder });
}

export async function testMcpConnection(
  url: string,
  token: string,
  targetSymbol?: string
): Promise<McpTestResult | null> {
  if (!isTauriRuntime()) return null;
  return invoke<McpTestResult>("test_mcp_connection", {
    url,
    token,
    targetSymbol,
  });
}

export interface AddKeyframeInput {
  triggerType: "price_cross" | "time_reached";
  price: number | null;
  timeUtc: string | null;
  action: "BUY" | "SELL" | "HOLD" | "COMPOSE";
  note: string;
}

export async function addKeyframe(
  input: AddKeyframeInput
): Promise<StrategyContract | null> {
  if (!isTauriRuntime()) return null;
  return invoke<StrategyContract>("add_keyframe", {
    triggerType: input.triggerType,
    price: input.price,
    timeUtc: input.timeUtc,
    action: input.action,
    note: input.note,
  });
}

export async function deleteKeyframe(
  id: string
): Promise<StrategyContract | null> {
  if (!isTauriRuntime()) return null;
  return invoke<StrategyContract>("delete_keyframe", { id });
}

export async function placeSingleOrder(input: {
  side: "buy" | "sell";
  volume: number;
  price?: number | null;
  slPips?: number | null;
  tpPips?: number | null;
  comment?: string;
}): Promise<TradeActionResult | null> {
  if (!isTauriRuntime()) return null;
  return invoke<TradeActionResult>("place_single_order", {
    side: input.side,
    volume: input.volume,
    price: input.price ?? null,
    slPips: input.slPips ?? 100,
    tpPips: input.tpPips ?? 50,
    comment: input.comment ?? null,
  });
}

export async function placeGridOrders(input: {
  side: "buy" | "sell";
  volume: number;
  multiplier: number;
  levels: number;
  distancePips: number;
  slPips?: number | null;
  tpPips?: number | null;
}): Promise<TradeActionResult | null> {
  if (!isTauriRuntime()) return null;
  return invoke<TradeActionResult>("place_grid_orders", {
    side: input.side,
    volume: input.volume,
    multiplier: input.multiplier,
    levels: input.levels,
    distancePips: input.distancePips,
    slPips: input.slPips ?? 100,
    tpPips: input.tpPips ?? 50,
  });
}

export async function closeSinglePosition(
  ticket: string,
  symbol?: string
): Promise<TradeActionResult | null> {
  if (!isTauriRuntime()) return null;
  return invoke<TradeActionResult>("close_single_position", {
    ticket,
    symbol: symbol ?? null,
  });
}

export async function deletePendingOrder(
  ticket: string,
  symbol?: string
): Promise<TradeActionResult | null> {
  if (!isTauriRuntime()) return null;
  return invoke<TradeActionResult>("delete_pending_order", {
    ticket,
    symbol: symbol ?? null,
  });
}

export async function closeSymbolGrid(
  symbol?: string
): Promise<TradeActionResult | null> {
  if (!isTauriRuntime()) return null;
  return invoke<TradeActionResult>("close_symbol_grid", {
    symbol: symbol ?? null,
  });
}
