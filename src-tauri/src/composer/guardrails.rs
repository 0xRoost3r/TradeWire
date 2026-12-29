use crate::state::{BTC_RESERVE_USD, StrategyContract};

pub const TP_MIN: i32 = 20;
pub const TP_MAX: i32 = 200;
pub const DISTANCE_MIN: i32 = 20;
pub const HOLD_GRID_DISTANCE: i32 = 2000;
pub const PRE_NEWS_MIN_DISTANCE: i32 = 120;
pub const VOLUME_MIN: f64 = 0.01;
pub const VOLUME_MAX: f64 = 0.10;
pub const MULTIPLIER_MIN: f64 = 1.0;
pub const MULTIPLIER_MAX: f64 = 2.0;
pub const ALARM_OPEN_LOTS: f64 = 0.51;
pub const BTC_RESERVE_LOCK_USD: f64 = BTC_RESERVE_USD;
pub const VOLUME_CAP_LADDER: [f64; 5] = [0.02, 0.09, 0.30, 0.51, 0.68];

/// Computes equity available for the EA-attached symbol (BTC lock removed).
pub fn compute_xau_available_equity(equity: f64) -> f64 {
    if !equity.is_finite() {
        return 0.0;
    }
    equity.max(0.0)
}

/// Validates hard floating stoploss (in cents <= 0) against XAU available equity.
/// Returns `(clamped_stoploss_cents, force_hold_grid, optional_warning)`.
pub fn validate_stoploss_risk(stoploss_cents: f64, equity: f64) -> (f64, bool, Option<String>) {
    let xau_available = compute_xau_available_equity(equity);
    let normalized_sl = if stoploss_cents.is_finite() {
        if stoploss_cents > 0.0 {
            -stoploss_cents
        } else {
            stoploss_cents
        }
    } else {
        -10000.0
    };

    if xau_available <= 0.0 {
        return (
            0.0,
            true,
            Some("Available equity <= $0 — kích hoạt HOLD_GRID.".to_string()),
        );
    }

    let max_loss_cents = xau_available * 100.0;
    if normalized_sl.abs() > max_loss_cents {
        let clamped = -(max_loss_cents * 100.0).round() / 100.0;
        return (
            clamped,
            false,
            Some(format!(
                "Stoploss {:.0}c vượt XAU available equity (${:.2}) — kẹp về {:.0}c.",
                normalized_sl, xau_available, clamped
            )),
        );
    }

    (normalized_sl, false, None)
}

pub fn normalize_mode_ea(raw: &str) -> String {
    match raw.trim().to_lowercase().as_str() {
        "duong" => "duong".to_string(),
        _ => "am".to_string(),
    }
}

/// Convenience wrapper when only `equity` is needed (no active lot alarm or hit action).
pub fn enforce_guardrails(strategy: &mut StrategyContract, equity: f64) {
    let _ = enforce_guardrails_with_context(strategy, equity, 0.0, None);
}

/// Applies mandatory hard guardrails before any strategy is persisted or written to MT5:
/// - Lock BTC $4k reserve & compute XAU available equity
/// - Validate/clamp `stoploss` against `xau_available_equity * 100` (force `hold_grid` if `<= 0`)
/// - Clamp `volume_cap_tier` (`<= 1` when `xau_available_equity < 2000`)
/// - Normalize `mode_ea` (`"am" | "duong"`), clamp `volume` `[0.01, 0.10]`, `multiplier` `[1.0, 2.0]`
/// - Force `hold_grid` if `open_lots >= 0.51` or hit keyframe action == `"HOLD"`
/// - Enforce hit keyframe direction (`"BUY"` clears `sell_zone`, `"SELL"` clears `buy_zone`)
/// - Enforce `HOLD_GRID` (`zones = null`, `distance = 2000`, `takeprofit = 20`)
/// - Enforce both zones `null` (even when `!hold_grid`) -> `distance >= 2000`
/// - Clamp `takeprofit` `[20, 200]`, `distance` `[20, 2000]`
/// - Enforce `pre_news_active` -> `distance >= 120`
pub fn enforce_guardrails_with_context(
    strategy: &mut StrategyContract,
    equity: f64,
    open_lots: f64,
    hit_action: Option<&str>,
) -> Vec<String> {
    let mut warnings = Vec::new();

    strategy.btc_reserve_lock = BTC_RESERVE_LOCK_USD;
    let xau_available = compute_xau_available_equity(equity);

    strategy.volume_cap_tier = strategy.volume_cap_tier.min(VOLUME_CAP_LADDER.len() - 1);
    if xau_available < 2000.0 {
        strategy.volume_cap_tier = strategy.volume_cap_tier.min(1);
    }

    strategy.mode_ea = normalize_mode_ea(&strategy.mode_ea);

    if !strategy.volume.is_finite() {
        strategy.volume = 0.02;
    }
    strategy.volume = strategy.volume.clamp(VOLUME_MIN, VOLUME_MAX);

    if !strategy.multiplier.is_finite() {
        strategy.multiplier = 1.3;
    }
    strategy.multiplier = strategy.multiplier.clamp(MULTIPLIER_MIN, MULTIPLIER_MAX);

    let (clamped_sl, force_hold_equity, sl_warn) =
        validate_stoploss_risk(strategy.stoploss, equity);
    strategy.stoploss = clamped_sl;
    if let Some(w) = sl_warn {
        warnings.push(w);
    }
    if force_hold_equity {
        strategy.hold_grid = true;
    }

    if open_lots.is_finite() && open_lots >= ALARM_OPEN_LOTS {
        strategy.hold_grid = true;
        warnings.push(format!(
            "Open lots {:.2} >= 0.51 — kích hoạt ALARM HOLD_GRID.",
            open_lots
        ));
    }

    if let Some(action) = hit_action {
        match action.trim().to_uppercase().as_str() {
            "BUY" => {
                strategy.sell_zone = None;
            }
            "SELL" => {
                strategy.buy_zone = None;
            }
            "HOLD" => {
                strategy.hold_grid = true;
            }
            _ => {}
        }
    }

    if let Some(ref mut bz) = strategy.buy_zone {
        if bz.low > bz.high {
            std::mem::swap(&mut bz.low, &mut bz.high);
        }
    }
    if let Some(ref mut sz) = strategy.sell_zone {
        if sz.low > sz.high {
            std::mem::swap(&mut sz.low, &mut sz.high);
        }
    }

    if let Some(ref mut ng) = strategy.news_guard {
        ng.min_distance = ng.min_distance.max(PRE_NEWS_MIN_DISTANCE);
    }

    if strategy.hold_grid {
        strategy.buy_zone = None;
        strategy.sell_zone = None;
        strategy.distance = HOLD_GRID_DISTANCE;
        strategy.takeprofit = TP_MIN;
        ensure_min_keyframes(strategy);
        return warnings;
    }

    strategy.takeprofit = strategy.takeprofit.clamp(TP_MIN, TP_MAX);
    strategy.distance = strategy.distance.clamp(DISTANCE_MIN, HOLD_GRID_DISTANCE);

    if strategy.buy_zone.is_none() && strategy.sell_zone.is_none() {
        strategy.distance = strategy.distance.max(HOLD_GRID_DISTANCE);
    }

    if strategy
        .news_guard
        .as_ref()
        .is_some_and(|ng| ng.pre_news_active)
    {
        strategy.distance = strategy.distance.max(PRE_NEWS_MIN_DISTANCE);
    }

    ensure_min_keyframes(strategy);
    warnings
}

/// Ensures at least 2 pending `price_cross` keyframes always exist:
/// a ceiling (Resistance / `SELL`) and a floor (Support / `BUY` or `HOLD`).
pub fn ensure_min_keyframes(strategy: &mut StrategyContract) {
    ensure_min_keyframes_for_price(strategy, None);
}

/// Same as `ensure_min_keyframes`, allowing callers (compose, hot-swap, hold_grid)
/// to anchor future Resistance/Support keyframes to the live market price (`bid`/`last`).
/// Never uses `avg_buy`/`avg_sell` as the anchor because those are historical entry prices.
pub fn ensure_min_keyframes_for_price(strategy: &mut StrategyContract, price_hint: Option<f64>) {
    let ref_price = price_hint
        .filter(|p| p.is_finite() && *p > 0.0)
        .or_else(|| strategy.buy_zone.as_ref().map(|z| (z.low + z.high) / 2.0))
        .or_else(|| strategy.sell_zone.as_ref().map(|z| (z.low + z.high) / 2.0))
        .or_else(|| {
            strategy
                .keyframes
                .iter()
                .filter_map(|k| k.price)
                .next()
        })
        .unwrap_or(3640.0);

    let sym_upper = strategy.symbol.to_uppercase();
    let offset = if sym_upper.contains("XAU") || sym_upper.contains("GOLD") {
        // Exness Gold pip size: $1.00 = 10 pips (pip_size = 0.10).
        ((strategy.distance.clamp(120, 400) as f64) * 0.10).max(12.0)
    } else if sym_upper.contains("BTC") {
        // BTC scale: ~1.5% swing band (minimum $200) so levels are meaningful.
        (ref_price * 0.015).max(200.0)
    } else {
        (ref_price * 0.005).max(0.001)
    };
    let ceil_price = ((ref_price + offset) * 100.0).round() / 100.0;
    let floor_price = ((ref_price - offset).max(0.01) * 100.0).round() / 100.0;

    // Cross-symbol sanity guard: drop bogus price_cross keyframes wildly outside
    // [0.5 * ref_price, 2.0 * ref_price] (e.g. XAU ~3,640 leaking onto BTC ~49,300 chart).
    if ref_price > 0.0 {
        let min_ok = ref_price * 0.5;
        let max_ok = ref_price * 2.0;
        strategy.keyframes.retain(|k| {
            if k.status != "PENDING" || k.trigger_type != "price_cross" {
                return true;
            }
            match k.price {
                Some(p) => p.is_finite() && p >= min_ok && p <= max_ok,
                None => false,
            }
        });
    }

    let pending_prices: Vec<f64> = strategy
        .keyframes
        .iter()
        .filter(|k| k.status == "PENDING" && k.trigger_type == "price_cross")
        .filter_map(|k| k.price)
        .collect();

    let has_resistance = pending_prices.iter().any(|&p| p > ref_price);
    let has_support = pending_prices.iter().any(|&p| p < ref_price);

    let rev = strategy.rev;
    if !has_resistance {
        strategy.keyframes.push(crate::state::Keyframe {
            id: format!("kf-res-{}", rev),
            trigger_type: "price_cross".to_string(),
            price: Some(ceil_price),
            time_utc: None,
            action: "SELL".to_string(),
            note: "Trần (Resistance)".to_string(),
            status: "PENDING".to_string(),
        });
    }

    if !has_support {
        strategy.keyframes.push(crate::state::Keyframe {
            id: format!("kf-sup-{}", rev),
            trigger_type: "price_cross".to_string(),
            price: Some(floor_price),
            time_utc: None,
            action: if strategy.hold_grid {
                "HOLD".to_string()
            } else {
                "BUY".to_string()
            },
            note: "Đáy (Support)".to_string(),
            status: "PENDING".to_string(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::CockpitState;

    #[test]
    fn always_enforces_at_least_resistance_and_support_keyframes() {
        let mut s = CockpitState::default().strategy;
        s.rev = 200;
        // Historical avg_buy is far away (3600.0); live price hint is 3640.0.
        s.avg_buy = Some(3600.0);
        s.buy_zone = None;
        s.sell_zone = None;
        s.keyframes.clear();

        ensure_min_keyframes_for_price(&mut s, Some(3640.0));
        let pending: Vec<_> = s
            .keyframes
            .iter()
            .filter(|k| k.status == "PENDING" && k.trigger_type == "price_cross")
            .collect();
        assert!(pending.len() >= 2);
        // Must bracket live price 3640.0, NOT historical avg_buy 3600.0.
        assert!(pending.iter().any(|k| k.price.unwrap() > 3640.0 && k.note.contains("Resistance")));
        assert!(pending.iter().any(|k| k.price.unwrap() < 3640.0 && k.price.unwrap() > 3600.0 && k.note.contains("Support")));
    }

    #[test]
    fn adds_missing_support_when_only_resistance_exists() {
        let mut s = CockpitState::default().strategy;
        s.rev = 201;
        s.avg_buy = Some(3640.0);
        s.buy_zone = None;
        s.sell_zone = None;
        s.keyframes = vec![crate::state::Keyframe {
            id: "kf-only-res".to_string(),
            trigger_type: "price_cross".to_string(),
            price: Some(3660.0),
            time_utc: None,
            action: "SELL".to_string(),
            note: "Kháng cự H1".to_string(),
            status: "PENDING".to_string(),
        }];

        ensure_min_keyframes_for_price(&mut s, Some(3640.0));
        let pending: Vec<_> = s
            .keyframes
            .iter()
            .filter(|k| k.status == "PENDING" && k.trigger_type == "price_cross")
            .collect();
        assert_eq!(pending.len(), 2);
        assert!(pending.iter().any(|k| k.price.unwrap() == 3660.0));
        assert!(pending.iter().any(|k| k.price.unwrap() < 3640.0));
    }

    #[test]
    fn drops_cross_symbol_xau_keyframes_on_btc_chart() {
        let mut s = CockpitState::default().strategy;
        s.rev = 202;
        s.symbol = "BTCUSDc".to_string();
        s.buy_zone = None;
        s.sell_zone = None;
        s.keyframes = vec![
            crate::state::Keyframe {
                id: "bad-xau-1".to_string(),
                trigger_type: "price_cross".to_string(),
                price: Some(3655.0),
                time_utc: None,
                action: "SELL".to_string(),
                note: "Stale XAU".to_string(),
                status: "PENDING".to_string(),
            },
            crate::state::Keyframe {
                id: "bad-xau-2".to_string(),
                trigger_type: "price_cross".to_string(),
                price: Some(3622.0),
                time_utc: None,
                action: "BUY".to_string(),
                note: "Stale XAU".to_string(),
                status: "PENDING".to_string(),
            },
        ];

        ensure_min_keyframes_for_price(&mut s, Some(49300.0));
        let pending: Vec<_> = s
            .keyframes
            .iter()
            .filter(|k| k.status == "PENDING" && k.trigger_type == "price_cross")
            .collect();
        assert_eq!(pending.len(), 2);
        assert!(pending.iter().all(|k| k.price.unwrap() > 40000.0));
        assert!(pending.iter().any(|k| k.price.unwrap() > 49300.0));
        assert!(pending.iter().any(|k| k.price.unwrap() < 49300.0));
    }
}
