//+------------------------------------------------------------------+
//| TradeWire_EA.mq5                                                 |
//| All-in-one EA: guarded DCA grid + built-in chart overlay & HUD   |
//+------------------------------------------------------------------+
#property copyright "TradeWire"
#property version   "3.00"

#include <Trade\Trade.mqh>
#include "..\Include\TradeWire_Json.mqh"

input long InpMagic       = 20261226;
input int  InpPollMs      = 250;
input bool InpDrawOverlay = true;

const string TW_PREFIX    = "TW_OVL_";

CTrade     g_trade;
long       g_last_rev     = -1;
long       g_ovl_last_rev = -1;
TWStrategy g_strategy;
string     g_last_err_key = "";

bool       g_has_avg_buy  = false;
double     g_avg_buy      = 0.0;
bool       g_has_avg_sell = false;
double     g_avg_sell     = 0.0;

datetime   g_last_m5_bar    = 0;
datetime   g_last_h1_bar    = 0;
datetime   g_last_bars_emit = 0;
datetime   g_last_news_emit = 0;

int OnInit()
{
   g_trade.SetExpertMagicNumber(InpMagic);
   g_trade.SetDeviationInPoints(30);
   g_trade.SetAsyncMode(false);

   g_ovl_last_rev = -1;
   FolderCreate("omt_bridge");
   RemoveLegacyOverlayIndicator();

   EventSetMillisecondTimer(MathMax(50, InpPollMs));

   PollStrategyFile();
   EmitStateJson();
   if(InpDrawOverlay)
      RenderOverlay();
   EmitBarsIfNeeded(true);
   EmitNewsIfNeeded(true);
   return(INIT_SUCCEEDED);
}

void OnDeinit(const int reason)
{
   EventKillTimer();
   ObjectsDeleteAll(0, TW_PREFIX);
   g_ovl_last_rev = -1;
}

void OnTimer()
{
   PollStrategyFile();
   EmitStateJson();
   if(InpDrawOverlay)
      RenderOverlay();
   EmitBarsIfNeeded(false);
   EmitNewsIfNeeded(false);
}

// Exness/Cent account detection: covers USC, CNT, USX, EUC, EURC, GBPC, *CENT*,
// and Exness lowercase 'c' symbol suffix (e.g. XAUUSDc, BTCUSDc).
bool TW_IsCentAccount(const string symbol)
{
   string accCur = AccountInfoString(ACCOUNT_CURRENCY);
   StringToUpper(accCur);
   if(accCur == "USC" || accCur == "CNT" || accCur == "USX" ||
      accCur == "EUC" || accCur == "EURC" || accCur == "GBPC" ||
      StringFind(accCur, "CENT") >= 0)
      return true;

   int symLen = StringLen(symbol);
   if(symLen >= 7 && StringSubstr(symbol, symLen - 1, 1) == "c")
      return true;

   return false;
}

// Exness broker pip size: for XAU/GOLD, $1.00 price move = 10 pips (1 pip = 0.10)
// regardless of whether the symbol uses 2 or 3 decimal digits.
double TW_PipSize(const string symbol)
{
   string symUpper = symbol;
   StringToUpper(symUpper);
   if(StringFind(symUpper, "XAU") >= 0 || StringFind(symUpper, "GOLD") >= 0)
      return 0.10;

   int digits = (int)SymbolInfoInteger(symbol, SYMBOL_DIGITS);
   double point = SymbolInfoDouble(symbol, SYMBOL_POINT);
   if(point <= 0.0)
      point = _Point;
   return (digits == 3 || digits == 5) ? 10.0 * point : point;
}

void OnTick()
{
   double bid = SymbolInfoDouble(_Symbol, SYMBOL_BID);
   double ask = SymbolInfoDouble(_Symbol, SYMBOL_ASK);
   if(bid <= 0.0 || ask <= 0.0)
      return;

   double pip_size = TW_PipSize(_Symbol);
   bool isCent = TW_IsCentAccount(_Symbol);

   int    buyCount   = 0;
   int    sellCount  = 0;
   double buyLots    = 0.0;
   double sellLots   = 0.0;
   double buyWPrice  = 0.0;
   double sellWPrice = 0.0;
   double lowestBuy  = 0.0;
   double highestBuy = 0.0;
   double lowestSell = 0.0;
   double highestSell = 0.0;
   double lastBuyLot = 0.0;
   double lastSellLot = 0.0;
   long   lastBuyTime = -1;
   long   lastSellTime = -1;

   double totalSymbolLots = 0.0;
   double eaFloatingCents = 0.0;

   int totalPos = PositionsTotal();
   for(int i = totalPos - 1; i >= 0; i--)
   {
      ulong ticket = PositionGetTicket(i);
      if(ticket == 0)
         continue;
      if(PositionGetString(POSITION_SYMBOL) != _Symbol)
         continue;

      double vol = PositionGetDouble(POSITION_VOLUME);
      totalSymbolLots += vol;

      if(PositionGetInteger(POSITION_MAGIC) != InpMagic)
         continue;

      long   ptype = PositionGetInteger(POSITION_TYPE);
      double openP = PositionGetDouble(POSITION_PRICE_OPEN);
      long   ptMsc = PositionGetInteger(POSITION_TIME_MSC);
      double pnl   = PositionGetDouble(POSITION_PROFIT) + PositionGetDouble(POSITION_SWAP);
      eaFloatingCents += isCent ? pnl : (pnl * 100.0);

      if(ptype == POSITION_TYPE_BUY)
      {
         buyCount++;
         buyLots   += vol;
         buyWPrice += openP * vol;
         if(lowestBuy == 0.0 || openP < lowestBuy)   lowestBuy  = openP;
         if(highestBuy == 0.0 || openP > highestBuy) highestBuy = openP;
         if(ptMsc >= lastBuyTime)
         {
            lastBuyTime = ptMsc;
            lastBuyLot  = vol;
         }
      }
      else if(ptype == POSITION_TYPE_SELL)
      {
         sellCount++;
         sellLots   += vol;
         sellWPrice += openP * vol;
         if(lowestSell == 0.0 || openP < lowestSell)   lowestSell  = openP;
         if(highestSell == 0.0 || openP > highestSell) highestSell = openP;
         if(ptMsc >= lastSellTime)
         {
            lastSellTime = ptMsc;
            lastSellLot  = vol;
         }
      }
   }

   if(g_last_rev <= 0)
      return;

   // 1. Hard Floating Stoploss (Cents)
   if(g_strategy.stoploss < 0.0 && (buyCount + sellCount) > 0 && eaFloatingCents <= g_strategy.stoploss)
   {
      CloseBasketByMagic(-1);
      return;
   }

   // 2. Basket TakeProfit [20, 200] pips
   int tp = MathMax(20, MathMin(200, g_strategy.takeprofit));
   double avgBuy  = (buyLots > 0.0) ? (buyWPrice / buyLots) : 0.0;
   double avgSell = (sellLots > 0.0) ? (sellWPrice / sellLots) : 0.0;

   if(buyCount > 0 && avgBuy > 0.0 && bid >= avgBuy + tp * pip_size)
      CloseBasketByMagic(POSITION_TYPE_BUY);

   if(sellCount > 0 && avgSell > 0.0 && ask <= avgSell - tp * pip_size)
      CloseBasketByMagic(POSITION_TYPE_SELL);

   // 3. New Entry Gate
   if(g_strategy.hold_grid || g_strategy.mode == "MANUAL" || totalSymbolLots >= 0.51)
      return;
   if(g_strategy.mode != "AUTO_PILOT" && g_strategy.mode != "HITL")
      return;

   // 4. Volume Cap Ladder
   double caps[5] = {0.02, 0.09, 0.30, 0.51, 0.68};
   int tier = MathMax(0, MathMin(4, g_strategy.volume_cap_tier));
   double cap = caps[tier];
   double headroom = cap - totalSymbolLots;

   double minLot = SymbolInfoDouble(_Symbol, SYMBOL_VOLUME_MIN);
   if(minLot <= 0.0) minLot = 0.01;
   if(headroom + 1e-8 < minLot)
      return;

   int dist = MathMax(20, g_strategy.distance);
   double mult = (g_strategy.multiplier >= 1.0) ? g_strategy.multiplier : 1.0;

   // 5. Grid Step & mode_ea ("am" | "duong")
   if(g_strategy.buy_zone.active && ask <= g_strategy.buy_zone.high)
   {
      if(buyCount == 0)
      {
         if(ask >= g_strategy.buy_zone.low)
         {
            double lot = NormalizeLot(MathMin(g_strategy.volume, headroom));
            if(lot >= minLot && g_trade.Buy(lot, _Symbol, ask, 0.0, 0.0, "TW_BUY_0"))
            {
               totalSymbolLots += lot;
               headroom = cap - totalSymbolLots;
            }
         }
      }
      else
      {
         bool stepOk = (g_strategy.mode_ea == "duong")
                       ? (ask >= highestBuy + dist * pip_size)
                       : (ask <= lowestBuy - dist * pip_size);
         if(stepOk && headroom + 1e-8 >= minLot && totalSymbolLots < 0.51)
         {
            double lot = NormalizeLot(MathMin(lastBuyLot * mult, headroom));
            if(lot >= minLot && g_trade.Buy(lot, _Symbol, ask, 0.0, 0.0, "TW_BUY_DCA"))
            {
               totalSymbolLots += lot;
               headroom = cap - totalSymbolLots;
            }
         }
      }
   }

   if(totalSymbolLots >= 0.51 || headroom + 1e-8 < minLot)
      return;

   if(g_strategy.sell_zone.active && bid >= g_strategy.sell_zone.low)
   {
      if(sellCount == 0)
      {
         if(bid <= g_strategy.sell_zone.high)
         {
            double lot = NormalizeLot(MathMin(g_strategy.volume, headroom));
            if(lot >= minLot)
               g_trade.Sell(lot, _Symbol, bid, 0.0, 0.0, "TW_SELL_0");
         }
      }
      else
      {
         bool stepOk = (g_strategy.mode_ea == "duong")
                       ? (bid <= lowestSell - dist * pip_size)
                       : (bid >= highestSell + dist * pip_size);
         if(stepOk)
         {
            double lot = NormalizeLot(MathMin(lastSellLot * mult, headroom));
            if(lot >= minLot)
               g_trade.Sell(lot, _Symbol, bid, 0.0, 0.0, "TW_SELL_DCA");
         }
      }
   }
}

double NormalizeLot(double lot)
{
   double minLot  = SymbolInfoDouble(_Symbol, SYMBOL_VOLUME_MIN);
   double maxLot  = SymbolInfoDouble(_Symbol, SYMBOL_VOLUME_MAX);
   double lotStep = SymbolInfoDouble(_Symbol, SYMBOL_VOLUME_STEP);
   if(minLot <= 0.0)  minLot  = 0.01;
   if(maxLot <= 0.0)  maxLot  = 100.0;
   if(lotStep <= 0.0) lotStep = 0.01;

   if(lot < minLot) return 0.0;
   if(lot > maxLot) lot = maxLot;

   int digits = 0;
   double s = lotStep;
   while(MathAbs(s - MathRound(s)) > 1e-6 && digits < 8)
   {
      s *= 10.0;
      digits++;
   }

   double steps = MathFloor((lot + 1e-8) / lotStep);
   double norm  = NormalizeDouble(steps * lotStep, digits);
   if(norm > maxLot) norm = NormalizeDouble(maxLot, digits);
   if(norm < minLot) return 0.0;
   return norm;
}

void CloseBasketByMagic(const int posTypeFilter)
{
   for(int i = PositionsTotal() - 1; i >= 0; i--)
   {
      ulong ticket = PositionGetTicket(i);
      if(ticket == 0)
         continue;
      if(PositionGetString(POSITION_SYMBOL) != _Symbol)
         continue;
      if(PositionGetInteger(POSITION_MAGIC) != InpMagic)
         continue;
      if(posTypeFilter >= 0 && PositionGetInteger(POSITION_TYPE) != posTypeFilter)
         continue;
      g_trade.PositionClose(ticket);
   }
}

// Removes any legacy standalone TradeWire_Overlay indicator so objects never duplicate.
void RemoveLegacyOverlayIndicator()
{
   int total = ChartIndicatorsTotal(0, 0);
   for(int i = total - 1; i >= 0; i--)
   {
      string name = ChartIndicatorName(0, 0, i);
      if(StringFind(name, "TradeWire_Overlay") >= 0)
         ChartIndicatorDelete(0, 0, name);
   }
}

void DrawZoneRect(const string name, const TWZone &zone, const color clr)
{
   if(!zone.active)
   {
      ObjectDelete(0, name);
      return;
   }

   datetime t1 = TimeCurrent() - 3600;
   datetime t2 = TimeCurrent() + 7200;

   if(ObjectFind(0, name) < 0)
      ObjectCreate(0, name, OBJ_RECTANGLE, 0, t1, zone.high, t2, zone.low);
   else
   {
      ObjectSetInteger(0, name, OBJPROP_TIME, 0, t1);
      ObjectSetDouble(0, name, OBJPROP_PRICE, 0, zone.high);
      ObjectSetInteger(0, name, OBJPROP_TIME, 1, t2);
      ObjectSetDouble(0, name, OBJPROP_PRICE, 1, zone.low);
   }

   ObjectSetInteger(0, name, OBJPROP_COLOR, clr);
   ObjectSetInteger(0, name, OBJPROP_FILL, true);
   ObjectSetInteger(0, name, OBJPROP_BACK, true);
   ObjectSetInteger(0, name, OBJPROP_SELECTABLE, false);
}

void ExtendZoneTime(const string name)
{
   if(ObjectFind(0, name) < 0)
      return;
   datetime t1 = TimeCurrent() - 3600;
   datetime t2 = TimeCurrent() + 7200;
   ObjectSetInteger(0, name, OBJPROP_TIME, 0, t1);
   ObjectSetInteger(0, name, OBJPROP_TIME, 1, t2);
}

void DrawKeyframes(const TWStrategy &strat)
{
   ObjectsDeleteAll(0, TW_PREFIX + "KF_");

   int sec = PeriodSeconds(_Period);
   if(sec <= 0) sec = 300;
   // Anchor well left of the current candle and align right-to-left so labels never clip off the price scale.
   datetime labelTime = TimeCurrent() - sec * 12;
   int count = ArraySize(strat.keyframes);
   for(int i = 0; i < count; i++)
   {
      TWKeyframe kf = strat.keyframes[i];
      if(kf.status != "PENDING" || kf.trigger_type != "price_cross")
         continue;
      if(!kf.has_price || kf.price <= 0.0)
         continue;

      color clr = clrDodgerBlue;
      if(kf.action == "BUY")       clr = clrMediumSpringGreen;
      else if(kf.action == "SELL") clr = clrTomato;
      else if(kf.action == "HOLD") clr = clrGold;

      string lineName = StringFormat("%sKF_LINE_%d", TW_PREFIX, i);
      ObjectCreate(0, lineName, OBJ_HLINE, 0, 0, kf.price);
      ObjectSetInteger(0, lineName, OBJPROP_COLOR, clr);
      ObjectSetInteger(0, lineName, OBJPROP_STYLE, STYLE_DASH);
      ObjectSetInteger(0, lineName, OBJPROP_WIDTH, 2);
      ObjectSetInteger(0, lineName, OBJPROP_BACK, false);
      ObjectSetInteger(0, lineName, OBJPROP_TIMEFRAMES, OBJ_ALL_PERIODS);
      ObjectSetInteger(0, lineName, OBJPROP_SELECTABLE, false);

      string txtName = StringFormat("%sKF_TXT_%d", TW_PREFIX, i);
      string label = (kf.note != "")
         ? StringFormat("%s %s | %s", kf.action, DoubleToString(kf.price, _Digits), kf.note)
         : StringFormat("%s %s", kf.action, DoubleToString(kf.price, _Digits));
      ObjectCreate(0, txtName, OBJ_TEXT, 0, labelTime, kf.price);
      ObjectSetString(0, txtName, OBJPROP_TEXT, label + " ");
      ObjectSetString(0, txtName, OBJPROP_FONT, "Consolas");
      ObjectSetInteger(0, txtName, OBJPROP_FONTSIZE, 9);
      ObjectSetInteger(0, txtName, OBJPROP_COLOR, clr);
      ObjectSetInteger(0, txtName, OBJPROP_ANCHOR, ANCHOR_RIGHT_LOWER);
      ObjectSetInteger(0, txtName, OBJPROP_BACK, false);
      ObjectSetInteger(0, txtName, OBJPROP_SELECTABLE, false);
   }
}

void UpdateAvgLine(const string lineName, const string txtName, const string labelPrefix, const bool active, const double price)
{
   if(!active || price <= 0.0)
   {
      ObjectDelete(0, lineName);
      ObjectDelete(0, txtName);
      return;
   }

   if(ObjectFind(0, lineName) < 0)
      ObjectCreate(0, lineName, OBJ_HLINE, 0, 0, price);
   else
      ObjectSetDouble(0, lineName, OBJPROP_PRICE, 0, price);

   ObjectSetInteger(0, lineName, OBJPROP_COLOR, clrOrange);
   ObjectSetInteger(0, lineName, OBJPROP_STYLE, STYLE_DASH);
   ObjectSetInteger(0, lineName, OBJPROP_WIDTH, 1);
   ObjectSetInteger(0, lineName, OBJPROP_BACK, true);
   ObjectSetInteger(0, lineName, OBJPROP_SELECTABLE, false);

   int sec = PeriodSeconds(_Period);
   if(sec <= 0) sec = 300;
   datetime labelTime = TimeCurrent() - sec * 12;
   if(ObjectFind(0, txtName) < 0)
      ObjectCreate(0, txtName, OBJ_TEXT, 0, labelTime, price);
   else
   {
      ObjectSetInteger(0, txtName, OBJPROP_TIME, 0, labelTime);
      ObjectSetDouble(0, txtName, OBJPROP_PRICE, 0, price);
   }
   ObjectSetString(0, txtName, OBJPROP_TEXT, StringFormat("%s %s ", labelPrefix, DoubleToString(price, _Digits)));
   ObjectSetString(0, txtName, OBJPROP_FONT, "Consolas");
   ObjectSetInteger(0, txtName, OBJPROP_FONTSIZE, 8);
   ObjectSetInteger(0, txtName, OBJPROP_COLOR, clrOrange);
   ObjectSetInteger(0, txtName, OBJPROP_ANCHOR, ANCHOR_RIGHT_LOWER);
   ObjectSetInteger(0, txtName, OBJPROP_SELECTABLE, false);
}

void SetHudLabel(const string name, const int yDist, const string text, const color clr)
{
   if(ObjectFind(0, name) < 0)
   {
      ObjectCreate(0, name, OBJ_LABEL, 0, 0, 0);
      ObjectSetInteger(0, name, OBJPROP_CORNER, CORNER_LEFT_UPPER);
      ObjectSetInteger(0, name, OBJPROP_XDISTANCE, 12);
      ObjectSetInteger(0, name, OBJPROP_YDISTANCE, yDist);
      ObjectSetString(0, name, OBJPROP_FONT, "Consolas");
      ObjectSetInteger(0, name, OBJPROP_FONTSIZE, 9);
      ObjectSetInteger(0, name, OBJPROP_SELECTABLE, false);
   }
   ObjectSetString(0, name, OBJPROP_TEXT, text);
   ObjectSetInteger(0, name, OBJPROP_COLOR, clr);
}

string FormatCountdown(const long diffSec)
{
   string sign = (diffSec >= 0) ? "T-" : "T+";
   long absSec = (diffSec >= 0) ? diffSec : -diffSec;
   long hrs = absSec / 3600;
   long min = (absSec % 3600) / 60;
   long sec = absSec % 60;
   return StringFormat("%s%02I64d:%02I64d:%02I64d", sign, hrs, min, sec);
}

void RenderOverlay()
{
   if(g_last_rev <= 0)
   {
      SetHudLabel(TW_PREFIX + "HUD_1", 34, "OMT Waiting for strategy JSON...", clrSilver);
      SetHudLabel(TW_PREFIX + "HUD_2", 52, "NEXT HIGH NEWS: --", clrSilver);
      SetHudLabel(TW_PREFIX + "HUD_3", 70, "GUARD: Pre-News Off", clrSilver);
      ChartRedraw(0);
      return;
   }

   if(g_last_rev != g_ovl_last_rev)
   {
      g_ovl_last_rev = g_last_rev;
      DrawZoneRect(TW_PREFIX + "BUY_ZONE", g_strategy.buy_zone, C'16,90,68');
      DrawZoneRect(TW_PREFIX + "SELL_ZONE", g_strategy.sell_zone, C'120,34,42');
      DrawKeyframes(g_strategy);
   }

   ExtendZoneTime(TW_PREFIX + "BUY_ZONE");
   ExtendZoneTime(TW_PREFIX + "SELL_ZONE");

   UpdateAvgLine(TW_PREFIX + "AVG_BUY",  TW_PREFIX + "AVG_BUY_TXT",  "AVG BUY",  g_has_avg_buy,  g_avg_buy);
   UpdateAvgLine(TW_PREFIX + "AVG_SELL", TW_PREFIX + "AVG_SELL_TXT", "AVG SELL", g_has_avg_sell, g_avg_sell);

   string modelLabel = (g_strategy.ai_model != "") ? g_strategy.ai_model : "gemini-4-helium";
   string line1 = StringFormat("OMT Rev #%I64d | %s | %s | %s", g_strategy.rev, _Symbol, g_strategy.mode, modelLabel);
   SetHudLabel(TW_PREFIX + "HUD_1", 34, line1, clrSilver);

   bool inPreNewsWindow = false;
   if(g_strategy.news_guard.active && g_strategy.news_guard.event_time_utc > 0)
   {
      long diff = g_strategy.news_guard.event_time_utc - (long)TimeGMT();
      inPreNewsWindow = (diff >= -900 && diff <= 900);
      string title = (g_strategy.news_guard.title != "") ? g_strategy.news_guard.title : "USD HIGH";
      string line2 = StringFormat("NEXT HIGH NEWS: %s | %s", title, FormatCountdown(diff));
      SetHudLabel(TW_PREFIX + "HUD_2", 52, line2, (inPreNewsWindow ? clrOrange : clrSilver));
   }
   else
   {
      SetHudLabel(TW_PREFIX + "HUD_2", 52, "NEXT HIGH NEWS: None", clrSilver);
   }

   if(g_strategy.hold_grid)
      SetHudLabel(TW_PREFIX + "HUD_3", 70, "GUARD: [HOLD_GRID DIST >= 2000]", clrTomato);
   else if(inPreNewsWindow || g_strategy.pre_news_guard)
      SetHudLabel(TW_PREFIX + "HUD_3", 70, "GUARD: [PRE-NEWS ACTIVE: DIST >= 120]", clrOrange);
   else
      SetHudLabel(TW_PREFIX + "HUD_3", 70, "GUARD: Pre-News Off", clrSilver);

   ChartRedraw(0);
}

void WriteAckAtomic(const long rev, const string login, const string status, const string errorMsg)
{
   string errJson = (errorMsg == "") ? "null" : ("\"" + TW_EscapeJson(errorMsg) + "\"");
   string ack = StringFormat(
      "{\"rev\":%I64d,\"login\":\"%s\",\"applied_at\":%I64d,\"status\":\"%s\",\"error\":%s}",
      rev, TW_EscapeJson(login), (long)TimeGMT(), status, errJson
   );
   TW_WriteFileAtomic(TW_BRIDGE_DIR + "ack.json", ack);
}

void PollStrategyFile()
{
   string login = IntegerToString(AccountInfoInteger(ACCOUNT_LOGIN));
   string path  = TW_BRIDGE_DIR + "strategy_" + login + ".json";
   string raw   = TW_ReadFileShared(path);
   if(raw == "")
      return;

   TWStrategy parsed;
   if(!TW_ParseStrategy(raw, parsed))
   {
      long mtime = FileGetInteger(path, FILE_MODIFY_DATE, false);
      string errKey = StringFormat("%I64u:%I64d", TW_HashString(raw), mtime);
      if(errKey != g_last_err_key)
      {
         g_last_err_key = errKey;
         WriteAckAtomic(0, login, "error", "Failed to parse strategy JSON or rev <= 0");
      }
      return;
   }

   g_last_err_key = "";
   if(parsed.rev != g_last_rev)
   {
      g_strategy = parsed;
      g_last_rev = parsed.rev;
      WriteAckAtomic(g_strategy.rev, login, "ok", "");
      PrintFormat("TradeWire strategy synced: Rev #%I64d mode=%s mode_ea=%s hold=%s dist=%d tp=%d",
                  g_strategy.rev, g_strategy.mode, g_strategy.mode_ea,
                  (g_strategy.hold_grid ? "true" : "false"),
                  g_strategy.distance, g_strategy.takeprofit);
   }
}

int ComputeDailyPnlCents(const bool isCent, const double openFloatingCents)
{
   MqlDateTime dt;
   TimeToStruct(TimeCurrent(), dt);
   dt.hour = 0;
   dt.min  = 0;
   dt.sec  = 0;
   datetime dayStart = StructToTime(dt);

   double realizedCents = 0.0;
   if(HistorySelect(dayStart, TimeCurrent()))
   {
      int deals = HistoryDealsTotal();
      for(int i = 0; i < deals; i++)
      {
         ulong dealTicket = HistoryDealGetTicket(i);
         if(dealTicket == 0)
            continue;
         long entry = HistoryDealGetInteger(dealTicket, DEAL_ENTRY);
         if(entry != DEAL_ENTRY_OUT && entry != DEAL_ENTRY_INOUT)
            continue;
         string dealSym = HistoryDealGetString(dealTicket, DEAL_SYMBOL);
         // Daily Goal counts only the symbol attached to this EA.
         if(dealSym != _Symbol)
            continue;
         double net = HistoryDealGetDouble(dealTicket, DEAL_PROFIT)
                    + HistoryDealGetDouble(dealTicket, DEAL_SWAP)
                    + HistoryDealGetDouble(dealTicket, DEAL_COMMISSION);
         realizedCents += isCent ? net : (net * 100.0);
      }
   }
   return (int)MathRound(realizedCents + openFloatingCents);
}

void EmitStateJson()
{
   string login = IntegerToString(AccountInfoInteger(ACCOUNT_LOGIN));
   double bid = SymbolInfoDouble(_Symbol, SYMBOL_BID);
   double ask = SymbolInfoDouble(_Symbol, SYMBOL_ASK);

   string accCur = AccountInfoString(ACCOUNT_CURRENCY);
   StringToUpper(accCur);
   bool isCent = TW_IsCentAccount(_Symbol);
   double div  = isCent ? 100.0 : 1.0;

   double eq  = AccountInfoDouble(ACCOUNT_EQUITY) / div;
   double bal = AccountInfoDouble(ACCOUNT_BALANCE) / div;
   double fltRaw = AccountInfoDouble(ACCOUNT_PROFIT);
   double flt = fltRaw / div;
   double fltCents = isCent ? fltRaw : (fltRaw * 100.0);

   double pip_size = TW_PipSize(_Symbol);

   double openLots  = 0.0;
   double buyLots   = 0.0;
   double buyWPrice = 0.0;
   double sellLots  = 0.0;
   double sellWPrice = 0.0;
   double weightedPips = 0.0;
   double symFloatingRaw = 0.0;
   bool   btcOpen   = false;

   for(int i = PositionsTotal() - 1; i >= 0; i--)
   {
      ulong ticket = PositionGetTicket(i);
      if(ticket == 0)
         continue;

      string rawSym = PositionGetString(POSITION_SYMBOL);
      if(rawSym != _Symbol)
         continue;

      double posPnl = PositionGetDouble(POSITION_PROFIT) + PositionGetDouble(POSITION_SWAP);
      symFloatingRaw += posPnl;

      if(true)
      {
         double vol   = PositionGetDouble(POSITION_VOLUME);
         double openP = PositionGetDouble(POSITION_PRICE_OPEN);
         long   ptype = PositionGetInteger(POSITION_TYPE);

         openLots += vol;
         if(ptype == POSITION_TYPE_BUY)
         {
            buyLots   += vol;
            buyWPrice += openP * vol;
            if(pip_size > 0.0)
               weightedPips += ((bid - openP) / pip_size) * vol;
         }
         else if(ptype == POSITION_TYPE_SELL)
         {
            sellLots   += vol;
            sellWPrice += openP * vol;
            if(pip_size > 0.0)
               weightedPips += ((openP - ask) / pip_size) * vol;
         }
      }
   }

   double symFloatingUsd   = symFloatingRaw / div;
   double symFloatingCents = isCent ? symFloatingRaw : (symFloatingRaw * 100.0);
   eq  = bal + symFloatingUsd;
   flt = symFloatingUsd;

   g_has_avg_buy  = (buyLots > 0.0);
   g_avg_buy      = g_has_avg_buy ? (buyWPrice / buyLots) : 0.0;
   g_has_avg_sell = (sellLots > 0.0);
   g_avg_sell     = g_has_avg_sell ? (sellWPrice / sellLots) : 0.0;

   string avgBuyJson  = g_has_avg_buy ? DoubleToString(g_avg_buy, _Digits) : "null";
   string avgSellJson = g_has_avg_sell ? DoubleToString(g_avg_sell, _Digits) : "null";
   int floatingPips   = (openLots > 0.0) ? (int)MathRound(weightedPips / openLots) : 0;
   int dailyPnlCents  = ComputeDailyPnlCents(isCent, symFloatingCents);
   bool overlayOk     = InpDrawOverlay;
   bool connected     = (bool)TerminalInfoInteger(TERMINAL_CONNECTED);

   string json = StringFormat(
      "{\"connected\":%s,\"login\":\"%s\",\"symbol\":\"%s\",\"bid\":%s,\"ask\":%s,"
      "\"currency\":\"%s\",\"is_cent\":%s,\"units_normalized\":true,"
      "\"equity\":%.2f,\"balance\":%.2f,\"floating_usd\":%.2f,\"floating_pips\":%d,"
      "\"open_lots\":%.2f,\"avg_buy\":%s,\"avg_sell\":%s,\"btc_open\":%s,"
      "\"daily_pnl_cents\":%d,\"daily_goal_cents\":200,"
      "\"overlay_attached\":%s,\"last_sync_ms\":%d}",
      (connected ? "true" : "false"),
      TW_EscapeJson(login),
      TW_EscapeJson(_Symbol),
      DoubleToString(bid, _Digits),
      DoubleToString(ask, _Digits),
      TW_EscapeJson(accCur),
      (isCent ? "true" : "false"),
      eq, bal, flt, floatingPips, openLots,
      avgBuyJson, avgSellJson,
      (btcOpen ? "true" : "false"),
      dailyPnlCents,
      (overlayOk ? "true" : "false"),
      InpPollMs
   );
   TW_WriteFileAtomic(TW_BRIDGE_DIR + "state.json", json);
}

void EmitTimeframeBars(const ENUM_TIMEFRAMES tf, const string filename)
{
   MqlRates rates[];
   ArraySetAsSeries(rates, false);
   int copied = CopyRates(_Symbol, tf, 0, 48, rates);
   if(copied <= 0)
      return;

   string out = "[";
   for(int i = 0; i < copied; i++)
   {
      if(i > 0) out += ",";
      out += StringFormat("[%I64d,%s,%s,%s,%s]",
                          (long)rates[i].time,
                          DoubleToString(rates[i].open, _Digits),
                          DoubleToString(rates[i].high, _Digits),
                          DoubleToString(rates[i].low, _Digits),
                          DoubleToString(rates[i].close, _Digits));
   }
   out += "]";
   TW_WriteFileAtomic(TW_BRIDGE_DIR + filename, out);
}

void EmitBarsIfNeeded(const bool force)
{
   datetime m5Bar = iTime(_Symbol, PERIOD_M5, 0);
   datetime h1Bar = iTime(_Symbol, PERIOD_H1, 0);
   datetime now   = TimeCurrent();

   if(!force && m5Bar == g_last_m5_bar && h1Bar == g_last_h1_bar && (now - g_last_bars_emit < 30))
      return;

   EmitTimeframeBars(PERIOD_M5, "m5.json");
   EmitTimeframeBars(PERIOD_H1, "h1.json");
   g_last_m5_bar    = m5Bar;
   g_last_h1_bar    = h1Bar;
   g_last_bars_emit = now;
}

string FormatUtcIso8601(const long utcEpoch)
{
   MqlDateTime dt;
   TimeToStruct((datetime)utcEpoch, dt);
   return StringFormat("%04d-%02d-%02dT%02d:%02d:%02dZ",
                       dt.year, dt.mon, dt.day, dt.hour, dt.min, dt.sec);
}

void EmitNewsIfNeeded(const bool force)
{
   datetime now = TimeCurrent();
   if(!force && (now - g_last_news_emit < 60))
      return;
   g_last_news_emit = now;

   datetime nowGmt = TimeGMT();
   MqlDateTime dt;
   TimeToStruct(nowGmt, dt);
   long sinceWeekStart = (long)dt.day_of_week * 86400 + (long)dt.hour * 3600 + (long)dt.min * 60 + (long)dt.sec;
   datetime weekStartGmt = (datetime)((long)nowGmt - sinceWeekStart);
   datetime weekEndGmt   = weekStartGmt + 7 * 86400;

   long srvTime = (long)TimeTradeServer();
   long serverOffset = (srvTime > 0 && nowGmt > 0) ? (srvTime - (long)nowGmt) : 0;
   if(MathAbs(serverOffset) > 86400)
      serverOffset = 0;
   datetime fromServer = (datetime)((long)weekStartGmt + serverOffset);
   datetime toServer   = (datetime)((long)weekEndGmt + serverOffset);

   MqlCalendarValue values[];
   int count = CalendarValueHistory(values, fromServer, toServer, NULL, "USD");

   string out = "[";
   bool first = true;
   if(count > 0)
   {
      for(int i = 0; i < count; i++)
      {
         MqlCalendarEvent ev;
         if(!CalendarEventById(values[i].event_id, ev))
            continue;
         if(ev.importance != CALENDAR_IMPORTANCE_HIGH)
            continue;

         long eventUtc = (long)values[i].time - serverOffset;
         string isoUtc = FormatUtcIso8601(eventUtc);
         if(!first) out += ",";
         first = false;
         out += StringFormat(
            "{\"title\":\"%s\",\"currency\":\"USD\",\"impact\":\"HIGH\",\"timestamp_utc\":\"%s\",\"event_time_utc\":%I64d}",
            TW_EscapeJson(ev.name), isoUtc, eventUtc
         );
      }
   }
   out += "]";
   TW_WriteFileAtomic(TW_BRIDGE_DIR + "news.json", out);
}
