//+------------------------------------------------------------------+
//| TradeWire_Overlay.mq5                                            |
//| Renders buy_zone, sell_zone, avg lines, keyframes, and News HUD  |
//+------------------------------------------------------------------+
#property copyright "TradeWire"
#property version   "2.00"
#property indicator_chart_window
#property indicator_plots 0

#include "..\Include\TradeWire_Json.mqh"

const string TW_PREFIX = "TW_OVL_";

long       g_last_rev  = -1;
bool       g_has_strat = false;
TWStrategy g_strat;

int OnInit()
{
   int count = 0;
   int total = ChartIndicatorsTotal(0, 0);
   for(int i = 0; i < total; i++)
   {
      string name = ChartIndicatorName(0, 0, i);
      if(StringFind(name, "TradeWire_Overlay") >= 0)
         count++;
   }
   if(count > 1)
      return(INIT_FAILED);

   IndicatorSetString(INDICATOR_SHORTNAME, "TradeWire_Overlay");
   g_last_rev  = -1;
   g_has_strat = false;

   EventSetMillisecondTimer(250);
   RefreshOverlay();
   return(INIT_SUCCEEDED);
}

void OnDeinit(const int reason)
{
   EventKillTimer();
   ObjectsDeleteAll(0, TW_PREFIX);
   g_last_rev  = -1;
   g_has_strat = false;
}

int OnCalculate(const int rates_total,
                const int prev_calculated,
                const datetime &time[],
                const double &open[],
                const double &high[],
                const double &low[],
                const double &close[],
                const long &tick_volume[],
                const long &volume[],
                const int &spread[])
{
   return(rates_total);
}

void OnTimer()
{
   RefreshOverlay();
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
   datetime labelTime = TimeCurrent() + sec * 3;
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
      ObjectSetString(0, txtName, OBJPROP_TEXT, " " + label);
      ObjectSetString(0, txtName, OBJPROP_FONT, "Consolas");
      ObjectSetInteger(0, txtName, OBJPROP_FONTSIZE, 9);
      ObjectSetInteger(0, txtName, OBJPROP_COLOR, clr);
      ObjectSetInteger(0, txtName, OBJPROP_ANCHOR, ANCHOR_LEFT_LOWER);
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

   datetime labelTime = TimeCurrent() + 1800;
   if(ObjectFind(0, txtName) < 0)
      ObjectCreate(0, txtName, OBJ_TEXT, 0, labelTime, price);
   else
   {
      ObjectSetInteger(0, txtName, OBJPROP_TIME, 0, labelTime);
      ObjectSetDouble(0, txtName, OBJPROP_PRICE, 0, price);
   }
   ObjectSetString(0, txtName, OBJPROP_TEXT, StringFormat(" %s %s", labelPrefix, DoubleToString(price, _Digits)));
   ObjectSetString(0, txtName, OBJPROP_FONT, "Consolas");
   ObjectSetInteger(0, txtName, OBJPROP_FONTSIZE, 8);
   ObjectSetInteger(0, txtName, OBJPROP_COLOR, clrOrange);
   ObjectSetInteger(0, txtName, OBJPROP_ANCHOR, ANCHOR_LEFT_LOWER);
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

void RefreshOverlay()
{
   string login = IntegerToString(AccountInfoInteger(ACCOUNT_LOGIN));
   string stratPath = TW_BRIDGE_DIR + "strategy_" + login + ".json";
   string rawStrat  = TW_ReadFileShared(stratPath);

   if(rawStrat != "")
   {
      TWStrategy parsed;
      if(TW_ParseStrategy(rawStrat, parsed))
      {
         bool revChanged = (!g_has_strat || parsed.rev != g_last_rev);
         g_strat = parsed;
         g_has_strat = true;

         if(revChanged)
         {
            g_last_rev = parsed.rev;
            DrawZoneRect(TW_PREFIX + "BUY_ZONE", g_strat.buy_zone, C'16,90,68');
            DrawZoneRect(TW_PREFIX + "SELL_ZONE", g_strat.sell_zone, C'120,34,42');
            DrawKeyframes(g_strat);
         }
      }
   }

   if(!g_has_strat)
   {
      SetHudLabel(TW_PREFIX + "HUD_1", 16, "OMT Waiting for strategy JSON...", clrSilver);
      SetHudLabel(TW_PREFIX + "HUD_2", 34, "NEXT HIGH NEWS: --", clrSilver);
      SetHudLabel(TW_PREFIX + "HUD_3", 52, "GUARD: Pre-News Off", clrSilver);
      ChartRedraw(0);
      return;
   }

   // Every tick: keep zone right/left times extended so zones never drift off-screen
   ExtendZoneTime(TW_PREFIX + "BUY_ZONE");
   ExtendZoneTime(TW_PREFIX + "SELL_ZONE");

   // Live avg_buy / avg_sell from state.json (fallback to strategy_<login>.json)
   bool   hasAvgBuy  = g_strat.has_avg_buy;
   double avgBuy     = g_strat.avg_buy;
   bool   hasAvgSell = g_strat.has_avg_sell;
   double avgSell    = g_strat.avg_sell;

   string rawState = TW_ReadFileShared(TW_BRIDGE_DIR + "state.json");
   if(rawState != "")
   {
      bool stHasBuy = false, stHasSell = false;
      double stBuy = 0.0, stSell = 0.0;
      if(TW_ParseStateAvg(rawState, stHasBuy, stBuy, stHasSell, stSell))
      {
         hasAvgBuy  = stHasBuy;
         avgBuy     = stBuy;
         hasAvgSell = stHasSell;
         avgSell    = stSell;
      }
   }

   UpdateAvgLine(TW_PREFIX + "AVG_BUY",  TW_PREFIX + "AVG_BUY_TXT",  "AVG BUY",  hasAvgBuy,  avgBuy);
   UpdateAvgLine(TW_PREFIX + "AVG_SELL", TW_PREFIX + "AVG_SELL_TXT", "AVG SELL", hasAvgSell, avgSell);

   // 3-Line Top-Left HUD
   string modelLabel = (g_strat.ai_model != "") ? g_strat.ai_model : "gemini-4-helium";
   string line1 = StringFormat("OMT Rev #%I64d | %s | %s", g_strat.rev, g_strat.mode, modelLabel);
   SetHudLabel(TW_PREFIX + "HUD_1", 16, line1, clrSilver);

   bool inPreNewsWindow = false;
   if(g_strat.news_guard.active && g_strat.news_guard.event_time_utc > 0)
   {
      long diff = g_strat.news_guard.event_time_utc - (long)TimeGMT();
      inPreNewsWindow = (diff >= -900 && diff <= 900);
      string title = (g_strat.news_guard.title != "") ? g_strat.news_guard.title : "USD HIGH";
      string line2 = StringFormat("NEXT HIGH NEWS: %s | %s", title, FormatCountdown(diff));
      SetHudLabel(TW_PREFIX + "HUD_2", 34, line2, (inPreNewsWindow ? clrOrange : clrSilver));
   }
   else
   {
      SetHudLabel(TW_PREFIX + "HUD_2", 34, "NEXT HIGH NEWS: None", clrSilver);
   }

   if(g_strat.hold_grid)
      SetHudLabel(TW_PREFIX + "HUD_3", 52, "GUARD: [HOLD_GRID DIST >= 2000]", clrTomato);
   else if(inPreNewsWindow || g_strat.pre_news_guard)
      SetHudLabel(TW_PREFIX + "HUD_3", 52, "GUARD: [PRE-NEWS ACTIVE: DIST >= 120]", clrOrange);
   else
      SetHudLabel(TW_PREFIX + "HUD_3", 52, "GUARD: Pre-News Off", clrSilver);

   ChartRedraw(0);
}
