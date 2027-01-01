// UnmanagedCallersOnly bridge used by the Lumina CLR host (CLR-6 typed
// marshalling, CLR-7 string returns).
using System;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace Lumina.Clr;

public static class Bridge
{
    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    public static unsafe void WriteLine(ushort* text, int length)
    {
        Console.WriteLine(new string((char*)text, 0, length));
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    public static void WriteLineInt(int x)
    {
        Console.WriteLine(x);
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    public static void WriteLineLong(long x)
    {
        Console.WriteLine(x);
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    public static void WriteLineFloat(float x)
    {
        Console.WriteLine(x);
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    public static void WriteLineDouble(double x)
    {
        Console.WriteLine(x);
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    public static void WriteLineBool(int x)
    {
        Console.WriteLine(x != 0);
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    public static void WriteLineChar(ushort x)
    {
        Console.WriteLine((char)x);
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    public static unsafe ushort* ReadLine()
    {
        var line = Console.ReadLine() ?? string.Empty;
        return (ushort*)Marshal.StringToHGlobalUni(line);
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    public static void FreeHGlobal(IntPtr pointer)
    {
        Marshal.FreeHGlobal(pointer);
    }
}
