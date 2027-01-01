// UnmanagedCallersOnly bridge used by the Lumina CLR host (CLR-6 typed
// marshalling, CLR-7 string returns, CLR-8 reflection).
#nullable enable
using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Reflection;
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

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    public static unsafe ushort* Invoke(ushort* typeName, ushort* methodName, ushort* argsJson)
    {
        string result;
        try
        {
            var type = ResolveType(new string((char*)typeName));
            var name = new string((char*)methodName);
            var rawArgs = System.Text.Json.JsonSerializer.Deserialize<System.Text.Json.JsonElement[]>(
                new string((char*)argsJson)) ?? Array.Empty<System.Text.Json.JsonElement>();
            var candidate = type
                .GetMethods(BindingFlags.Public | BindingFlags.Static)
                .Where(m => m.Name == name && m.GetParameters().Length == rawArgs.Length)
                .OrderBy(m => m.GetParameters().Count(p => p.ParameterType == typeof(double)))
                .FirstOrDefault()
                ?? throw new MissingMethodException(type.FullName, name);
            var args = rawArgs
                .Select((element, index) => ConvertArg(element, candidate.GetParameters()[index].ParameterType))
                .ToArray();
            var value = candidate.Invoke(null, args);
            result = value == null
                ? "null"
                : System.Text.Json.JsonSerializer.Serialize(value);
        }
        catch (Exception e)
        {
            result = System.Text.Json.JsonSerializer.Serialize(new Dictionary<string, string>
            {
                ["__clrError"] = e.Message,
            });
        }
        return (ushort*)Marshal.StringToHGlobalUni(result);
    }

    private static string? preloadDiagnostics;

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    public static unsafe void PreloadAssemblies(ushort* namesJson)
    {
        var names = System.Text.Json.JsonSerializer.Deserialize<string[]>(
            new string((char*)namesJson)) ?? Array.Empty<string>();
        var errors = new List<string>();
        foreach (var name in names)
        {
            try
            {
                Assembly.Load(new AssemblyName(name));
            }
            catch (Exception e)
            {
                errors.Add($"{name}: {e.Message}");
            }
        }
        preloadDiagnostics = errors.Count == 0 ? "preload ok" : string.Join("; ", errors);
    }

    private static Type ResolveType(string name)
    {
        var byCoreLib = Type.GetType($"{name}, System.Private.CoreLib");
        if (byCoreLib != null)
        {
            return byCoreLib;
        }
        var direct = Type.GetType(name);
        if (direct != null)
        {
            return direct;
        }
        foreach (var assembly in AppDomain.CurrentDomain.GetAssemblies())
        {
            var candidate = assembly.GetType(name);
            if (candidate != null)
            {
                return candidate;
            }
        }
        // Last resort: load the type's assembly from the shared framework
        // directory (framework assemblies are not in the default TPA when the
        // host starts the runtime through hostfxr).
        try
        {
            var runtimeDir = System.Runtime.InteropServices.RuntimeEnvironment.GetRuntimeDirectory();
            var shortName = name.Substring(name.LastIndexOf('.') + 1);
            var loaded = Assembly.LoadFrom(Path.Combine(runtimeDir, shortName + ".dll"));
            var fromDisk = loaded.GetType(name);
            if (fromDisk != null)
            {
                return fromDisk;
            }
            throw new TypeLoadException(
                $"CLR type not found: {name} (preload={preloadDiagnostics}, runtimeDir={runtimeDir}, loadedAssemblies="
                + string.Join(",", AppDomain.CurrentDomain.GetAssemblies().Select(a => a.GetName().Name))
                + ")"
            );
        }
        catch (TypeLoadException)
        {
            throw;
        }
        catch (Exception e)
        {
            throw new TypeLoadException(
                $"CLR type not found: {name} ({e.Message}); preload={preloadDiagnostics}; loadedAssemblies="
                + string.Join(",", AppDomain.CurrentDomain.GetAssemblies().Select(a => a.GetName().Name))
            );
        }
    }

    private static object? ConvertArg(System.Text.Json.JsonElement element, Type target)
    {
        if (element.ValueKind == System.Text.Json.JsonValueKind.Null)
        {
            return null;
        }
        if (target == typeof(string))
        {
            return element.GetString();
        }
        if (target == typeof(bool))
        {
            return element.GetBoolean();
        }
        if (target == typeof(int))
        {
            return element.GetInt32();
        }
        if (target == typeof(long))
        {
            return element.GetInt64();
        }
        if (target == typeof(float))
        {
            return element.GetSingle();
        }
        if (target == typeof(double))
        {
            return element.GetDouble();
        }
        if (target == typeof(char))
        {
            return element.GetString()![0];
        }
        throw new InvalidCastException($"Unsupported CLR parameter type {target.Name}");
    }
}
