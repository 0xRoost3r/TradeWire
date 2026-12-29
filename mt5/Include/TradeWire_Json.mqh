//+------------------------------------------------------------------+
//| TradeWire_Json.mqh                                               |
//| UTF-8 FILE_BIN shared/atomic I/O and depth-tracked JSON parser   |
//+------------------------------------------------------------------+
#ifndef __TRADEWIRE_JSON_MQH__
#define __TRADEWIRE_JSON_MQH__

// Bridge sub-folder under MQL5\Files (matches Rust BRIDGE_DIR_NAME)
#define TW_BRIDGE_DIR "omt_bridge\\"

struct TWZone
{
   bool   active;
   double low;
   double high;
};

struct TWNewsGuard
{
   bool   active;
   string title;
   string impact;
   long   event_time_utc;
   bool   pre_news_active;
   int    min_distance;
};

struct TWKeyframe
{
   string id;
   string trigger_type;
   bool   has_price;
   double price;
   string time_utc;
   string action;
   string note;
   string status;
};

struct TWStrategy
{
   long        rev;
   string      login;
   string      symbol;
   string      mode;
   string      ai_model;
   TWZone      buy_zone;
   TWZone      sell_zone;
   string      mode_ea;
   double      volume;
   double      multiplier;
   int         volume_cap_tier;
   int         distance;
   int         takeprofit;
   double      stoploss;
   bool        hold_grid;
   bool        has_avg_buy;
   double      avg_buy;
   bool        has_avg_sell;
   double      avg_sell;
   bool        pre_news_guard;
   TWNewsGuard news_guard;
   string      analysis_vi;
   TWKeyframe  keyframes[];
};

ulong TW_HashString(const string s)
{
   uchar bytes[];
   int len = StringToCharArray(s, bytes, 0, WHOLE_ARRAY, CP_UTF8);
   ulong h = 14695981039346656037;
   for(int i = 0; i < len; i++)
   {
      h ^= (ulong)bytes[i];
      h *= 1099511628211;
   }
   return h;
}

string TW_EscapeJson(const string s)
{
   string out = "";
   int len = StringLen(s);
   for(int i = 0; i < len; i++)
   {
      ushort ch = StringGetCharacter(s, i);
      if(ch == '"')       out += "\\\"";
      else if(ch == '\\') out += "\\\\";
      else if(ch == '\n') out += "\\n";
      else if(ch == '\r') out += "\\r";
      else if(ch == '\t') out += "\\t";
      else if(ch == 0x08) out += "\\b";
      else if(ch == 0x0C) out += "\\f";
      else if(ch < 0x20)  out += StringFormat("\\u%04X", ch);
      else                out += ShortToString(ch);
   }
   return out;
}

string TW_UnescapeJson(const string s)
{
   int len = StringLen(s);
   if(StringFind(s, "\\") < 0)
      return s;

   string out = "";
   for(int i = 0; i < len; i++)
   {
      ushort ch = StringGetCharacter(s, i);
      if(ch == '\\' && i + 1 < len)
      {
         ushort nxt = StringGetCharacter(s, i + 1);
         if(nxt == '"')       { out += "\""; i++; }
         else if(nxt == '\\') { out += "\\"; i++; }
         else if(nxt == '/')  { out += "/";  i++; }
         else if(nxt == 'n')  { out += "\n"; i++; }
         else if(nxt == 'r')  { out += "\r"; i++; }
         else if(nxt == 't')  { out += "\t"; i++; }
         else if(nxt == 'b')  { out += ShortToString(0x08); i++; }
         else if(nxt == 'f')  { out += ShortToString(0x0C); i++; }
         else if(nxt == 'u' && i + 5 < len)
         {
            uint code = 0;
            bool ok = true;
            for(int k = 0; k < 4; k++)
            {
               ushort hx = StringGetCharacter(s, i + 2 + k);
               uint val = 0;
               if(hx >= '0' && hx <= '9')      val = (uint)(hx - '0');
               else if(hx >= 'a' && hx <= 'f') val = (uint)(10 + hx - 'a');
               else if(hx >= 'A' && hx <= 'F') val = (uint)(10 + hx - 'A');
               else { ok = false; break; }
               code = (code << 4) | val;
            }
            if(ok)
            {
               out += ShortToString((ushort)code);
               i += 5;
            }
            else
            {
               out += ShortToString(ch);
            }
         }
         else
         {
            out += ShortToString(nxt);
            i++;
         }
      }
      else
      {
         out += ShortToString(ch);
      }
   }
   return out;
}

string TW_ReadFileShared(const string filename)
{
   for(int attempt = 0; attempt < 3; attempt++)
   {
      ResetLastError();
      int handle = FileOpen(filename, FILE_READ | FILE_BIN | FILE_SHARE_READ | FILE_SHARE_WRITE);
      if(handle == INVALID_HANDLE)
      {
         int err = GetLastError();
         if(attempt < 2 && (err == 5004 || err == 5001 || err == 5002))
         {
            Sleep(15);
            continue;
         }
         return "";
      }

      ulong size = FileSize(handle);
      if(size == 0)
      {
         FileClose(handle);
         return "";
      }

      uchar buf[];
      ArrayResize(buf, (int)size);
      uint readBytes = FileReadArray(handle, buf, 0, (int)size);
      FileClose(handle);

      if(readBytes == 0)
         return "";

      // Strip UTF-8 BOM if present
      int startIdx = 0;
      if(readBytes >= 3 && buf[0] == 0xEF && buf[1] == 0xBB && buf[2] == 0xBF)
         startIdx = 3;

      int count = (int)readBytes - startIdx;
      if(count <= 0)
         return "";

      return CharArrayToString(buf, startIdx, count, CP_UTF8);
   }
   return "";
}

bool TW_WriteFileShared(const string filename, const string payload)
{
   int handle = FileOpen(filename, FILE_WRITE | FILE_BIN | FILE_SHARE_READ | FILE_SHARE_WRITE);
   if(handle == INVALID_HANDLE)
      return false;

   uchar buf[];
   int len = StringToCharArray(payload, buf, 0, WHOLE_ARRAY, CP_UTF8);
   if(len > 0 && buf[len - 1] == 0)
      len--;

   bool ok = true;
   if(len > 0)
      ok = (FileWriteArray(handle, buf, 0, len) == (uint)len);

   FileFlush(handle);
   FileClose(handle);
   return ok;
}

bool TW_WriteFileAtomic(const string filename, const string payload)
{
   string tmp = filename + ".tmp";
   if(!TW_WriteFileShared(tmp, payload))
      return false;

   if(FileMove(tmp, 0, filename, FILE_REWRITE))
      return true;

   // Fallback if FileMove encounters transient handle lock
   Sleep(15);
   if(FileMove(tmp, 0, filename, FILE_REWRITE))
      return true;

   FileDelete(tmp);
   return TW_WriteFileShared(filename, payload);
}

int TW_SkipWs(const string json, int pos, const int len)
{
   while(pos < len)
   {
      ushort ch = StringGetCharacter(json, pos);
      if(ch != ' ' && ch != '\t' && ch != '\r' && ch != '\n')
         break;
      pos++;
   }
   return pos;
}

int TW_FindStringEnd(const string json, const int quotePos, const int len)
{
   int i = quotePos + 1;
   while(i < len)
   {
      ushort ch = StringGetCharacter(json, i);
      if(ch == '\\')
      {
         i += 2;
         continue;
      }
      if(ch == '"')
         return i;
      i++;
   }
   return -1;
}

// Extracts a brace/bracket-delimited block starting at startPos ('{' or '[')
// while skipping string literals and escaped characters.
string TW_ExtractBlock(const string json, const int startPos, int &endPosOut)
{
   endPosOut = -1;
   int len = StringLen(json);
   if(startPos < 0 || startPos >= len)
      return "";

   ushort openCh = StringGetCharacter(json, startPos);
   ushort closeCh = (openCh == '{') ? '}' : ((openCh == '[') ? ']' : 0);
   if(closeCh == 0)
      return "";

   int depth = 0;
   int i = startPos;
   while(i < len)
   {
      ushort ch = StringGetCharacter(json, i);
      if(ch == '"')
      {
         int strEnd = TW_FindStringEnd(json, i, len);
         if(strEnd < 0)
            return "";
         i = strEnd + 1;
         continue;
      }
      if(ch == openCh)
         depth++;
      else if(ch == closeCh)
      {
         depth--;
         if(depth == 0)
         {
            endPosOut = i;
            return StringSubstr(json, startPos, i - startPos + 1);
         }
      }
      i++;
   }
   return "";
}

// Finds a top-level key inside a JSON object string `{...}`.
// Returns raw value token (for string: unescaped inner text; for object/array: raw block).
// Sets `isString` and `found` so callers can distinguish null/missing/string/number.
string TW_ExtractRawValueEx(const string objJson, const string key, bool &found, bool &isString)
{
   found = false;
   isString = false;

   int len = StringLen(objJson);
   int pos = TW_SkipWs(objJson, 0, len);
   if(pos >= len || StringGetCharacter(objJson, pos) != '{')
      return "";
   pos++;

   while(pos < len)
   {
      pos = TW_SkipWs(objJson, pos, len);
      if(pos >= len)
         break;

      ushort ch = StringGetCharacter(objJson, pos);
      if(ch == '}')
         break;
      if(ch == ',')
      {
         pos++;
         continue;
      }
      if(ch != '"')
      {
         pos++;
         continue;
      }

      int keyEnd = TW_FindStringEnd(objJson, pos, len);
      if(keyEnd < 0)
         break;
      string curKey = TW_UnescapeJson(StringSubstr(objJson, pos + 1, keyEnd - pos - 1));
      pos = TW_SkipWs(objJson, keyEnd + 1, len);
      if(pos >= len || StringGetCharacter(objJson, pos) != ':')
         break;

      pos = TW_SkipWs(objJson, pos + 1, len);
      if(pos >= len)
         break;

      ushort valCh = StringGetCharacter(objJson, pos);
      string rawVal = "";
      bool valIsStr = false;
      int nextPos = pos;

      if(valCh == '"')
      {
         int valEnd = TW_FindStringEnd(objJson, pos, len);
         if(valEnd < 0)
            break;
         rawVal = TW_UnescapeJson(StringSubstr(objJson, pos + 1, valEnd - pos - 1));
         valIsStr = true;
         nextPos = valEnd + 1;
      }
      else if(valCh == '{' || valCh == '[')
      {
         int blkEnd = -1;
         rawVal = TW_ExtractBlock(objJson, pos, blkEnd);
         if(blkEnd < 0)
            break;
         nextPos = blkEnd + 1;
      }
      else
      {
         int end = pos;
         while(end < len)
         {
            ushort c = StringGetCharacter(objJson, end);
            if(c == ',' || c == '}' || c == '\r' || c == '\n')
               break;
            end++;
         }
         rawVal = StringSubstr(objJson, pos, end - pos);
         StringTrimLeft(rawVal);
         StringTrimRight(rawVal);
         nextPos = end;
      }

      if(curKey == key)
      {
         found = true;
         isString = valIsStr;
         return rawVal;
      }

      pos = nextPos;
   }
   return "";
}

string TW_ExtractRawValue(const string json, const string key)
{
   bool found = false;
   bool isStr = false;
   return TW_ExtractRawValueEx(json, key, found, isStr);
}

bool TW_ExtractDoubleOpt(const string json, const string key, double &outVal)
{
   bool found = false;
   bool isStr = false;
   string raw = TW_ExtractRawValueEx(json, key, found, isStr);
   if(!found || (!isStr && (raw == "" || raw == "null")))
      return false;
   if(isStr && raw == "")
      return false;
   outVal = StringToDouble(raw);
   return true;
}

TWZone TW_ParseZone(const string json, const string key)
{
   TWZone z;
   z.active = false;
   z.low = 0.0;
   z.high = 0.0;

   bool found = false;
   bool isStr = false;
   string raw = TW_ExtractRawValueEx(json, key, found, isStr);
   if(!found || raw == "" || raw == "null")
      return z;

   z.low  = StringToDouble(TW_ExtractRawValue(raw, "low"));
   z.high = StringToDouble(TW_ExtractRawValue(raw, "high"));
   z.active = (z.high > z.low && z.low > 0.0);
   return z;
}

TWNewsGuard TW_ParseNewsGuard(const string json)
{
   TWNewsGuard ng;
   ng.active = false;
   ng.title = "";
   ng.impact = "";
   ng.event_time_utc = 0;
   ng.pre_news_active = false;
   ng.min_distance = 120;

   bool found = false;
   bool isStr = false;
   string raw = TW_ExtractRawValueEx(json, "news_guard", found, isStr);
   if(!found || raw == "" || raw == "null")
      return ng;

   ng.title           = TW_ExtractRawValue(raw, "title");
   ng.impact          = TW_ExtractRawValue(raw, "impact");
   ng.event_time_utc  = (long)StringToInteger(TW_ExtractRawValue(raw, "event_time_utc"));
   ng.pre_news_active = (TW_ExtractRawValue(raw, "pre_news_active") == "true");
   int minDist        = (int)StringToInteger(TW_ExtractRawValue(raw, "min_distance"));
   ng.min_distance    = (minDist > 0) ? minDist : 120;
   ng.active          = (ng.title != "" || ng.event_time_utc > 0);
   return ng;
}

void TW_ParseKeyframes(const string json, TWKeyframe &items[])
{
   ArrayResize(items, 0);

   bool found = false;
   bool isStr = false;
   string arrRaw = TW_ExtractRawValueEx(json, "keyframes", found, isStr);
   if(!found || arrRaw == "" || arrRaw == "null")
      return;

   int len = StringLen(arrRaw);
   int pos = TW_SkipWs(arrRaw, 0, len);
   if(pos >= len || StringGetCharacter(arrRaw, pos) != '[')
      return;
   pos++;

   while(pos < len)
   {
      pos = TW_SkipWs(arrRaw, pos, len);
      if(pos >= len)
         break;

      ushort ch = StringGetCharacter(arrRaw, pos);
      if(ch == ']')
         break;
      if(ch == ',')
      {
         pos++;
         continue;
      }
      if(ch == '{')
      {
         int endPos = -1;
         string itemJson = TW_ExtractBlock(arrRaw, pos, endPos);
         if(endPos < 0)
            break;

         TWKeyframe kf;
         kf.id           = TW_ExtractRawValue(itemJson, "id");
         kf.trigger_type = TW_ExtractRawValue(itemJson, "trigger_type");
         if(kf.trigger_type == "")
            kf.trigger_type = "price_cross";
         kf.has_price    = TW_ExtractDoubleOpt(itemJson, "price", kf.price);
         if(!kf.has_price)
            kf.price = 0.0;
         kf.time_utc     = TW_ExtractRawValue(itemJson, "time_utc");
         if(kf.time_utc == "null")
            kf.time_utc = "";

         kf.action = TW_ExtractRawValue(itemJson, "action");
         if(kf.action == "")
            kf.action = TW_ExtractRawValue(itemJson, "dir");

         kf.note = TW_ExtractRawValue(itemJson, "note");
         if(kf.note == "")
            kf.note = TW_ExtractRawValue(itemJson, "label");

         kf.status = TW_ExtractRawValue(itemJson, "status");
         if(kf.status == "")
            kf.status = "PENDING";

         int n = ArraySize(items);
         ArrayResize(items, n + 1);
         items[n] = kf;

         pos = endPos + 1;
         continue;
      }
      pos++;
   }
}

bool TW_ParseStrategy(const string json, TWStrategy &out)
{
   int len = StringLen(json);
   if(len < 10)
      return false;

   int start = TW_SkipWs(json, 0, len);
   if(start >= len || StringGetCharacter(json, start) != '{')
      return false;

   int endBlk = -1;
   string topObj = TW_ExtractBlock(json, start, endBlk);
   if(endBlk < 0 || topObj == "")
      return false;

   out.rev = (long)StringToInteger(TW_ExtractRawValue(topObj, "rev"));
   if(out.rev <= 0)
      return false;

   out.login    = TW_ExtractRawValue(topObj, "login");
   out.symbol   = TW_ExtractRawValue(topObj, "symbol");
   out.mode     = TW_ExtractRawValue(topObj, "mode");
   out.ai_model = TW_ExtractRawValue(topObj, "ai_model");
   if(out.ai_model == "")
      out.ai_model = TW_ExtractRawValue(topObj, "model_used");

   out.buy_zone  = TW_ParseZone(topObj, "buy_zone");
   out.sell_zone = TW_ParseZone(topObj, "sell_zone");

   out.mode_ea = TW_ExtractRawValue(topObj, "mode_ea");
   if(out.mode_ea == "")
      out.mode_ea = TW_ExtractRawValue(topObj, "order_mode");
   StringToLower(out.mode_ea);
   if(out.mode_ea != "am" && out.mode_ea != "duong")
      out.mode_ea = "am";

   if(!TW_ExtractDoubleOpt(topObj, "volume", out.volume))
   {
      if(!TW_ExtractDoubleOpt(topObj, "lot_base", out.volume))
         out.volume = 0.02;
   }

   if(!TW_ExtractDoubleOpt(topObj, "multiplier", out.multiplier))
   {
      if(!TW_ExtractDoubleOpt(topObj, "lot_multiplier", out.multiplier))
         out.multiplier = 1.3;
   }

   out.volume_cap_tier = (int)StringToInteger(TW_ExtractRawValue(topObj, "volume_cap_tier"));
   out.distance        = (int)StringToInteger(TW_ExtractRawValue(topObj, "distance"));
   out.takeprofit      = (int)StringToInteger(TW_ExtractRawValue(topObj, "takeprofit"));
   out.stoploss        = StringToDouble(TW_ExtractRawValue(topObj, "stoploss"));
   out.hold_grid       = (TW_ExtractRawValue(topObj, "hold_grid") == "true");

   out.has_avg_buy = TW_ExtractDoubleOpt(topObj, "avg_buy", out.avg_buy);
   if(!out.has_avg_buy || out.avg_buy <= 0.0)
   {
      out.has_avg_buy = false;
      out.avg_buy = 0.0;
   }

   out.has_avg_sell = TW_ExtractDoubleOpt(topObj, "avg_sell", out.avg_sell);
   if(!out.has_avg_sell || out.avg_sell <= 0.0)
   {
      out.has_avg_sell = false;
      out.avg_sell = 0.0;
   }

   out.news_guard = TW_ParseNewsGuard(topObj);
   bool legacyPreNews = (TW_ExtractRawValue(topObj, "pre_news_guard") == "true");
   out.pre_news_guard = (out.news_guard.active ? out.news_guard.pre_news_active : legacyPreNews);

   out.analysis_vi = TW_ExtractRawValue(topObj, "analysis_vi");
   TW_ParseKeyframes(topObj, out.keyframes);
   return true;
}

bool TW_ParseStateAvg(const string stateJson, bool &hasAvgBuy, double &avgBuy, bool &hasAvgSell, double &avgSell)
{
   hasAvgBuy = false;
   avgBuy = 0.0;
   hasAvgSell = false;
   avgSell = 0.0;

   int len = StringLen(stateJson);
   if(len < 2)
      return false;

   int start = TW_SkipWs(stateJson, 0, len);
   if(start >= len || StringGetCharacter(stateJson, start) != '{')
      return false;

   int endBlk = -1;
   string topObj = TW_ExtractBlock(stateJson, start, endBlk);
   if(endBlk < 0 || topObj == "")
      return false;

   hasAvgBuy = TW_ExtractDoubleOpt(topObj, "avg_buy", avgBuy);
   if(!hasAvgBuy || avgBuy <= 0.0)
   {
      hasAvgBuy = false;
      avgBuy = 0.0;
   }

   hasAvgSell = TW_ExtractDoubleOpt(topObj, "avg_sell", avgSell);
   if(!hasAvgSell || avgSell <= 0.0)
   {
      hasAvgSell = false;
      avgSell = 0.0;
   }
   return true;
}

#endif
