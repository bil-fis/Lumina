// UnmanagedCallersOnly bridge used by the Lumina CLR host (v0.1 PoC).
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
}
