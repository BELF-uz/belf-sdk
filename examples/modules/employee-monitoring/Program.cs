using System.Text.Json;
using System.Text.Json.Serialization;
using Belf.Modules.EmployeeMonitoring.Tests;

if (args.Contains("--self-test"))
{
    ModuleRuntimeTest.Run();
    var response = JsonSerializer.SerializeToElement(
        ModuleRuntime.Handle(ModuleRuntime.HealthRequest()),
        ModuleRuntime.Json);
    if (response.GetProperty("moduleId").GetString() != ModuleRuntime.ModuleId ||
        response.GetProperty("payload").GetProperty("status").GetString() != "ok" ||
        response.TryGetProperty("organizationId", out _))
    {
        throw new InvalidOperationException("runtime self-test failed");
    }
    Console.WriteLine(response.GetRawText());
    return;
}

if (args.Contains("--health"))
{
    Console.WriteLine(ModuleRuntime.Serialize(ModuleRuntime.Handle(ModuleRuntime.HealthRequest())));
    return;
}

// `--stdio`: announce readiness, then answer one frame per input line.
Console.WriteLine(ModuleRuntime.Serialize(ModuleRuntime.Ready()));
string? line;
while ((line = Console.ReadLine()) is not null)
{
    if (string.IsNullOrWhiteSpace(line))
    {
        continue;
    }
    using var document = JsonDocument.Parse(line);
    Console.WriteLine(ModuleRuntime.Serialize(ModuleRuntime.Handle(document.RootElement)));
}

static class ModuleRuntime
{
    public const string ModuleId = "employee-monitoring";

    // Module Protocol v1 omits absent optional fields such as organizationId,
    // deviceId, and idempotencyKey; hosts reject `null` for them.
    public static readonly JsonSerializerOptions Json = new()
    {
        DefaultIgnoreCondition = JsonIgnoreCondition.WhenWritingNull,
    };

    public static string Serialize(object envelope) => JsonSerializer.Serialize(envelope, Json);

    // The host waits for this message before it sends the first command.
    public static object Ready() => new
    {
        protocolVersion = 1,
        messageId = "ready",
        moduleId = ModuleId,
        kind = "health",
        name = "ready",
        timestamp = DateTimeOffset.UtcNow,
        payload = new { status = "ready" },
    };

    public static object Handle(JsonElement envelope)
    {
        if (envelope.GetProperty("protocolVersion").GetInt32() != 1 ||
            envelope.GetProperty("moduleId").GetString() != ModuleId)
        {
            throw new InvalidOperationException(
                $"runtime accepts Module Protocol v1 envelopes for {ModuleId}");
        }

        var messageId = envelope.GetProperty("messageId").GetString();
        var kind = envelope.GetProperty("kind").GetString();
        switch (kind)
        {
            case "health":
                return new
                {
                    protocolVersion = 1,
                    messageId = $"{messageId}:health",
                    moduleId = ModuleId,
                    kind = "health",
                    name = $"{ModuleId}.health",
                    timestamp = DateTimeOffset.UtcNow,
                    payload = new { status = "ok" },
                };
            case "command":
                // The contract declares no commands yet. Every command gets an
                // error that reuses its messageId and organization/device context.
                return new
                {
                    protocolVersion = 1,
                    messageId,
                    moduleId = ModuleId,
                    organizationId = OptionalString(envelope, "organizationId"),
                    deviceId = OptionalString(envelope, "deviceId"),
                    kind = "error",
                    name = $"{ModuleId}.unknown-command",
                    timestamp = DateTimeOffset.UtcNow,
                    payload = new { command = envelope.GetProperty("name").GetString() },
                };
            default:
                throw new InvalidOperationException($"runtime does not accept {kind} messages");
        }
    }

    public static JsonElement HealthRequest() => JsonSerializer.SerializeToElement(new
    {
        protocolVersion = 1,
        messageId = "health-check",
        moduleId = ModuleId,
        kind = "health",
        name = $"{ModuleId}.health",
        timestamp = DateTimeOffset.UtcNow,
        payload = new { },
    });

    static string? OptionalString(JsonElement envelope, string name) =>
        envelope.TryGetProperty(name, out var value) ? value.GetString() : null;
}
