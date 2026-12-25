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

        static IEndpoint Open()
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
            IEndpoint e = Open();
            return e != null && e.GetScalar(out level) == 0 && e.GetMute(out mute) == 0;
        }
        public static void Set(float v)
        {
            IEndpoint e = Open();
            if (e == null) return;
            e.SetScalar(Math.Max(0, Math.Min(1, v)), IntPtr.Zero);
            if (v > 0) e.SetMute(false, IntPtr.Zero);
        }
        public static void Mute(bool m) { IEndpoint e = Open(); if (e != null) e.SetMute(m, IntPtr.Zero); }
    }
}
