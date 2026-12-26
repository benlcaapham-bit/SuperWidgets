using System;
using System.ComponentModel;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;

namespace SuperWidgets
{
    // Tìm file chạy ở tiến trình riêng (mã ở src/Find), để lỗi hay bộ nhớ của nó không ảnh hưởng dock và widget.
    // Chỉ gọi từ luồng giao diện.
    static class FindFiles
    {
        [DllImport("user32")] static extern bool AllowSetForegroundWindow(int pid);
        static Process child; static bool wanted; static DateTime born;

        public static bool Ready { get { return child != null && !child.HasExited; } }

        public static void On() { wanted = true; if (!Ready) Launch(); }

        // Đóng stdin là lời báo thoát: nó tự lưu chỉ mục rồi kết thúc
        public static void Off()
        {
            wanted = false;
            if (child == null) return;
            try { child.StandardInput.Close(); } catch (IOException) { }
            child.Dispose(); child = null;
        }

        // Gọi mỗi giây: chết thì mở lại, nhưng không quá một lần mỗi phút
        public static void Tick() { if (wanted && !Ready && (DateTime.UtcNow - born).TotalSeconds > 60) Launch(); }

        static void Launch()
        {
            born = DateTime.UtcNow;
            if (child != null) { child.Dispose(); child = null; }
            try { child = Process.Start(new ProcessStartInfo(System.Reflection.Assembly.GetExecutingAssembly().Location, "--find") { UseShellExecute = false, RedirectStandardInput = true }); }
            catch (Win32Exception) { }
        }

        public static void Open(string q) { Send(string.IsNullOrEmpty(q) ? "show" : "show " + Convert.ToBase64String(Encoding.UTF8.GetBytes(q))); }
        // Xin quyền đưa ô tìm file lên trước ngay lúc bấm, vì lệnh mở chỉ gửi sau khi cửa sổ kính đã tan hẳn
        // (gửi sớm thì cửa sổ đó lọt vào ảnh nền của ô tìm)
        public static void Allow() { if (Ready) AllowSetForegroundWindow(child.Id); }
        public static bool Rescan() { return Send("rescan"); }
        public static void Full() { Send("full"); }

        static bool Send(string line)
        {
            if (!Ready) return false;
            try { AllowSetForegroundWindow(child.Id); child.StandardInput.WriteLine(line); child.StandardInput.Flush(); return true; }
            catch (IOException) { return false; } // vừa thoát xong
        }
    }
}
