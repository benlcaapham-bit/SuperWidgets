using System;
using System.Runtime.InteropServices;

namespace SuperWidgets
{
    // Âm lượng đầu ra mặc định của Windows
    static class Volume
    {
        [ComImport, Guid("BCDE0395-E52F-467C-8E3D-C4579291692E")] class Enumerator { }
        [ComImport, Guid("A95664D2-9614-4F35-A746-DE8DB63617E6"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
        interface IEnumerator { [PreserveSig] int EnumAudioEndpoints(int flow, int mask, out IntPtr c); [PreserveSig] int GetDefaultAudioEndpoint(int flow, int role, out IDevice d); }
        [ComImport, Guid("D666063F-1587-4E43-81F1-B948E807363F"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
        interface IDevice { [PreserveSig] int Activate([In] ref Guid iid, int ctx, IntPtr p, [MarshalAs(UnmanagedType.IUnknown)] out object o); }
        [ComImport, Guid("5CDF2C82-841E-4546-9722-0CF74078229A"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
        interface IEndpoint
        {
            int a(IntPtr p); int b(IntPtr p); int c(out int n); int d(float f, IntPtr g);
            [PreserveSig] int SetScalar(float f, IntPtr ctx);
            int e(out float f);
            [PreserveSig] int GetScalar(out float f);
            int h(int n, float f, IntPtr g); int i(int n, float f, IntPtr g); int j(int n, out float f); int k(int n, out float f);
            [PreserveSig] int SetMute([MarshalAs(UnmanagedType.Bool)] bool m, IntPtr ctx);
            [PreserveSig] int GetMute([MarshalAs(UnmanagedType.Bool)] out bool m);
        }

        [ComImport, Guid("C02216F6-8C67-4B5B-9D00-D008E73E0064"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
        interface IMeter { [PreserveSig] int GetPeakValue(out float f); }
        [ThreadStatic] static IEndpoint kept; [ThreadStatic] static IMeter meter; [ThreadStatic] static DateTime at;
        // Mở thiết bị mất công nên giữ lại vài giây; hết hạn thì mở lại để theo kịp khi đổi loa, tai nghe
        static IEndpoint Open()
        {
            if (kept != null && (DateTime.UtcNow - at).TotalSeconds < 3) return kept;
            at = DateTime.UtcNow; meter = null; return kept = Open0();
        }
        // Mức âm thanh đang phát, 0..1
        public static float Peak()
        {
            Open(); float f;
            try
            {
                if (meter == null) { IDevice d; object o; Guid id = typeof(IMeter).GUID; if (((IEnumerator)new Enumerator()).GetDefaultAudioEndpoint(0, 1, out d) != 0 || d.Activate(ref id, 23, IntPtr.Zero, out o) != 0) return 0; meter = (IMeter)o; }
                if (meter.GetPeakValue(out f) == 0) return f;
                kept = null; return 0;
            }
            catch (COMException) { meter = null; return 0; }
        }

        static IEndpoint Open0()
        {
            try
            {
                IDevice d; object o; Guid id = typeof(IEndpoint).GUID;
                if (((IEnumerator)new Enumerator()).GetDefaultAudioEndpoint(0, 1, out d) != 0) return null;
                return d.Activate(ref id, 23, IntPtr.Zero, out o) == 0 ? (IEndpoint)o : null;
            }
            catch (COMException) { return null; }
        }

        public static bool Read(out float level, out bool mute)
        {
            level = 0; mute = false;
            for (int i = 0; i < 2; i++)
            {
                IEndpoint e = Open(); if (e == null) return false;
                if (e.GetScalar(out level) == 0 && e.GetMute(out mute) == 0) return true;
                kept = null; // vừa rút loa hay tai nghe: mở thiết bị mặc định mới
            }
            return false;
        }
        public static void Set(float v)
        {
            kept = null; IEndpoint e = Open(); // chỉnh thì luôn chỉnh đúng thiết bị mặc định hiện tại
            if (e == null) return;
            e.SetScalar(Math.Max(0, Math.Min(1, v)), IntPtr.Zero);
            if (v > 0) e.SetMute(false, IntPtr.Zero);
        }
        public static void Mute(bool m) { kept = null; IEndpoint e = Open(); if (e != null) e.SetMute(m, IntPtr.Zero); }
    }
}
