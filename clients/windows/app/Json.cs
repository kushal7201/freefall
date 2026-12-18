// JSON in and out, and reads that never throw: a key that is missing or of
// another type gives the fallback, so a newer or broken engine cannot hurt.

using System;
using System.Collections;
using System.Collections.Generic;
using System.Globalization;
using System.Web.Script.Serialization;

namespace Freefall.App
{
    static class Json
    {
        static JavaScriptSerializer Make()
        {
            JavaScriptSerializer s = new JavaScriptSerializer();
            s.MaxJsonLength = int.MaxValue;
            s.RecursionLimit = 64;
            return s;
        }

        /// <summary>One JSON object, or null for anything else.</summary>
        public static Dictionary<string, object> Parse(string text)
        {
            if (string.IsNullOrEmpty(text)) return null;
            try { return Make().DeserializeObject(text) as Dictionary<string, object>; }
            catch (ArgumentException) { return null; }
            catch (InvalidOperationException) { return null; }
            catch (FormatException) { return null; }
            catch (OverflowException) { return null; }
        }

        public static string Write(object value)
        {
            return Make().Serialize(value);
        }

        /// <summary>One key per line, for a file people may open.</summary>
        public static string WriteLines(IDictionary<string, object> map)
        {
            List<string> keys = new List<string>(map.Keys);
            keys.Sort(StringComparer.Ordinal);
            List<string> lines = new List<string>();
            foreach (string k in keys) lines.Add("  " + Write(k) + ": " + Write(map[k]));
            return "{\r\n" + string.Join(",\r\n", lines.ToArray()) + "\r\n}\r\n";
        }

        /// <summary>{ "do": verb, key: value, ... }</summary>
        public static Dictionary<string, object> Do(string verb, params object[] pairs)
        {
            Dictionary<string, object> d = new Dictionary<string, object>();
            d["do"] = verb;
            for (int i = 0; i + 1 < pairs.Length; i += 2) d[(string)pairs[i]] = pairs[i + 1];
            return d;
        }
    }

    /// <summary>Typed reads from a parsed object.</summary>
    static class J
    {
        public static object Get(IDictionary<string, object> d, string key)
        {
            object v;
            return d != null && d.TryGetValue(key, out v) ? v : null;
        }

        public static string Str(IDictionary<string, object> d, string key, string fallback = "")
        {
            object v = Get(d, key);
            if (v == null || v is IDictionary || v is Array || v is ArrayList) return fallback;
            string s = v as string;
            return s ?? Convert.ToString(v, CultureInfo.InvariantCulture);
        }

        public static bool Bool(IDictionary<string, object> d, string key, bool fallback = false)
        {
            object v = Get(d, key);
            return v is bool ? (bool)v : fallback;
        }

        public static bool IsNumber(object v)
        {
            return v is int || v is long || v is decimal || v is double;
        }

        public static double Num(IDictionary<string, object> d, string key, double fallback = 0)
        {
            object v = Get(d, key);
            if (!IsNumber(v)) return fallback;
            double n = Convert.ToDouble(v, CultureInfo.InvariantCulture);
            return double.IsNaN(n) || double.IsInfinity(n) ? fallback : n;
        }

        public static long Long(IDictionary<string, object> d, string key, long fallback = 0)
        {
            double n = Num(d, key, fallback);
            if (n > 9.2e18 || n < -9.2e18) return fallback;
            object v = Get(d, key);
            if (v is long) return (long)v;
            if (v is int) return (int)v;
            return (long)n;
        }

        public static IList<object> List(IDictionary<string, object> d, string key)
        {
            object v = Get(d, key);
            object[] a = v as object[];
            if (a != null) return a;
            ArrayList l = v as ArrayList;
            return l != null ? l.ToArray() : new object[0];
        }

        public static List<Dictionary<string, object>> Maps(IDictionary<string, object> d, string key)
        {
            List<Dictionary<string, object>> found = new List<Dictionary<string, object>>();
            foreach (object o in List(d, key))
            {
                Dictionary<string, object> m = o as Dictionary<string, object>;
                if (m != null) found.Add(m);
            }
            return found;
        }

        public static List<string> Strings(IDictionary<string, object> d, string key)
        {
            List<string> found = new List<string>();
            foreach (object o in List(d, key))
            {
                string s = o as string;
                if (s != null) found.Add(s);
            }
            return found;
        }
    }
}
