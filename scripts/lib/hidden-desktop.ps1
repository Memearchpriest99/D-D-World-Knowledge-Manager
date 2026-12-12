# Runs a command line on a separate, never-displayed Windows desktop and returns its exit code.
# The e2e suite runs here (scripts/e2e.mjs): every window the tests open lives on that desktop, so a run is never
# seen on screen, never in the taskbar and never takes focus. Windows there count as shown, so WebView2 renders at
# full speed, unlike a hidden or minimised window. Output goes to this script's own stdout and stderr. Closing this
# script ends the command and everything it started.
param([Parameter(Mandatory = $true)][string]$CommandLine, [Parameter(Mandatory = $true)][string]$Cwd)

Add-Type @"
using System;
using System.Runtime.InteropServices;

public static class HiddenDesktop {
  [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
  struct StartupInfo {
    public int cb; public string reserved; public string desktop; public string title;
    public int x, y, width, height, xChars, yChars, fill, flags;
    public short show, reserved2; public IntPtr reserved3, stdIn, stdOut, stdErr;
  }
  [StructLayout(LayoutKind.Sequential)] struct ProcessInfo { public IntPtr process, thread; public int pid, tid; }
  [StructLayout(LayoutKind.Sequential)] struct BasicLimits {
    public long perProcessTime, perJobTime; public int flags; public UIntPtr minWs, maxWs; public int processes;
    public UIntPtr affinity; public int priority, scheduling;
  }
  [StructLayout(LayoutKind.Sequential)] struct IoCounters { public ulong a, b, c, d, e, f; }
  [StructLayout(LayoutKind.Sequential)] struct ExtendedLimits {
    public BasicLimits basic; public IoCounters io; public UIntPtr processMemory, jobMemory, peakProcess, peakJob;
  }

  [DllImport("user32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
  static extern IntPtr CreateDesktop(string name, IntPtr device, IntPtr mode, int flags, uint access, IntPtr security);
  [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
  static extern bool CreateProcess(string app, string cmd, IntPtr pa, IntPtr ta, bool inherit, int flags, IntPtr env,
    string cwd, ref StartupInfo si, out ProcessInfo pi);
  [DllImport("kernel32.dll")] static extern IntPtr GetStdHandle(int which);
  [DllImport("kernel32.dll")] static extern uint ResumeThread(IntPtr thread);
  [DllImport("kernel32.dll")] static extern uint WaitForSingleObject(IntPtr handle, uint ms);
  [DllImport("kernel32.dll")] static extern bool GetExitCodeProcess(IntPtr process, out uint code);
  [DllImport("kernel32.dll", CharSet = CharSet.Unicode)] static extern IntPtr CreateJobObject(IntPtr sa, string name);
  [DllImport("kernel32.dll")] static extern bool SetInformationJobObject(IntPtr job, int kind, ref ExtendedLimits info, int size);
  [DllImport("kernel32.dll")] static extern bool AssignProcessToJobObject(IntPtr job, IntPtr process);

  public static int Run(string desktopName, string commandLine, string cwd) {
    // GENERIC_ALL. Opens the desktop when it already exists, so an earlier run's desktop is reused.
    IntPtr desktop = CreateDesktop(desktopName, IntPtr.Zero, IntPtr.Zero, 0, 0x10000000, IntPtr.Zero);
    if (desktop == IntPtr.Zero) throw new Exception("CreateDesktop failed: error " + Marshal.GetLastWin32Error());

    // Everything the command starts is in this job, and the job ends them all when this script exits.
    IntPtr job = CreateJobObject(IntPtr.Zero, null);
    ExtendedLimits limits = new ExtendedLimits();
    limits.basic.flags = 0x2000; // JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
    SetInformationJobObject(job, 9, ref limits, Marshal.SizeOf(limits)); // JobObjectExtendedLimitInformation

    StartupInfo si = new StartupInfo();
    si.cb = Marshal.SizeOf(si);
    si.desktop = desktopName;
    si.flags = 0x100; // STARTF_USESTDHANDLES: the command writes to this script's stdout and stderr.
    si.stdIn = GetStdHandle(-10); si.stdOut = GetStdHandle(-11); si.stdErr = GetStdHandle(-12);
    ProcessInfo pi;
    // CREATE_SUSPENDED 0x4, so it joins the job before it starts anything. CREATE_NO_WINDOW 0x08000000.
    if (!CreateProcess(null, commandLine, IntPtr.Zero, IntPtr.Zero, true, 0x08000004, IntPtr.Zero, cwd, ref si, out pi))
      throw new Exception("CreateProcess failed: error " + Marshal.GetLastWin32Error());
    AssignProcessToJobObject(job, pi.process);
    ResumeThread(pi.thread);
    WaitForSingleObject(pi.process, 0xFFFFFFFF);
    uint code;
    GetExitCodeProcess(pi.process, out code);
    return (int)code;
  }
}
"@

exit [HiddenDesktop]::Run("dm-world-e2e", $CommandLine, $Cwd)
