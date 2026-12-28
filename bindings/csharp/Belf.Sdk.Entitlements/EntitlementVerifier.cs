using System.Runtime.InteropServices;
using System.Text.Json;

namespace Belf.Sdk.Entitlements;

public record Principal(string Kind, string Id, ulong AssignmentVersion);
public record LeaseContext(string Kid, string Sec1, ulong Now, string Version, string Iss,
    string Aud, string OrganizationId, string DeviceId, string DeviceKeyThumbprint,
    Principal Principal, string Module, string PackageDigest);
public record Claims(string Jti, ulong ExpiresAt, string[] Permissions, Dictionary<string, ulong> Limits);
public record Result(string Code, Claims? Claims);

public static class EntitlementVerifier
{
    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    private delegate nuint VerifyNative(byte[] input, nuint len, [Out] byte[] output, nuint capacity);

    private static readonly VerifyNative Native = Load();
    private static VerifyNative Load()
    {
        var path = Environment.GetEnvironmentVariable("BELF_ENTITLEMENT_LIBRARY");
        if (path == null || !Path.IsPathFullyQualified(path))
            throw new InvalidOperationException("Set absolute BELF_ENTITLEMENT_LIBRARY");
        return Marshal.GetDelegateForFunctionPointer<VerifyNative>(
            NativeLibrary.GetExport(NativeLibrary.Load(path), "belf_verify_lease_v1"));
    }

    public static Result Verify(string compact, LeaseContext context)
    {
        var input = JsonSerializer.SerializeToUtf8Bytes(new { compact, context }, JsonSerializerOptions.Web);
        var output = new byte[131072];
        var size = Native(input, (nuint)input.Length, output, (nuint)output.Length);
        if (size == 0 || size > (nuint)output.Length) return new("Invalid", null);
        return JsonSerializer.Deserialize<Result>(output.AsSpan(0, (int)size), JsonSerializerOptions.Web)
            ?? new("Invalid", null);
    }
}
