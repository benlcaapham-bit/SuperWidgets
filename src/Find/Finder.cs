using System;
using System.IO;
using System.Text;
using System.Threading;
using System.Windows.Forms;

namespace SuperFind
{
    // Điểm vào của tiến trình tìm file. SuperWidgets ra lệnh qua stdin, mỗi dòng một lệnh:
    //   show [câu tìm, UTF-8 rồi base64]   |   rescan   |   full
    // Stdin đóng nghĩa là SuperWidgets đã thoát hoặc đã chết: lưu chỉ mục rồi thoát theo.
    static class Finder
    {
        public static int Run()
        {
            using (Mutex one = new Mutex(false, @"Local\SuperWidgets.Find"))
            {
                // Bản trước có thể còn đang lưu chỉ mục và giữ phím tắt
                try { if (!one.WaitOne(20000)) return 1; }
                catch (AbandonedMutexException) { }
                Application.EnableVisualStyles();
                Application.SetCompatibleTextRenderingDefault(false);
                Engine engine = new Engine(); engine.Start();
                AppList apps = new AppList(); apps.RefreshIfOld();
                MainForm f = new MainForm(engine, apps);
                IntPtr made = f.Handle; // luồng đọc lệnh cần có handle để chuyển việc sang luồng giao diện
                Thread t = new Thread(delegate() { Listen(f); });
                t.IsBackground = true; t.Start();
                Application.Run(f);
                GC.KeepAlive(made);
                one.ReleaseMutex();
            }
            return 0;
        }

        static void Listen(MainForm f)
        {
            try
            {
                using (StreamReader r = new StreamReader(Console.OpenStandardInput(), Encoding.ASCII))
                {
                    string l;
                    while ((l = r.ReadLine()) != null)
                    {
                        string line = l;
                        f.BeginInvoke((Action)delegate { Do(f, line); });
                    }
                }
            }
            catch (IOException) { }
            catch (InvalidOperationException) { return; } // cửa sổ đã đóng
            try { f.BeginInvoke((Action)f.Quit); }
            catch (InvalidOperationException) { }
        }

        static void Do(MainForm f, string line)
        {
            if (line == "show") f.Reveal();
            else if (line == "rescan") f.Rescan();
            else if (line == "full") f.RevealAndGrant();
            else if (line.StartsWith("show ", StringComparison.Ordinal)) f.Reveal(Encoding.UTF8.GetString(Convert.FromBase64String(line.Substring(5))));
        }
    }
}
