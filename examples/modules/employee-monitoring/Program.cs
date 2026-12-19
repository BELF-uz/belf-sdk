using System.Text.Json;
using Belf.Modules.EmployeeMonitoring.Tests;

static object HandleEnvelope(JsonElement envelope)
{
    if (envelope.GetProperty("protocolVersion").GetInt32() != 1 ||
        envelope.GetProperty("kind").GetString() != "health")
    {
        throw new InvalidOperationException("runtime accepts a Module Protocol v1 health request");
    }

    return new
    {
        protocolVersion = 1,
        messageId = $"{envelope.GetProperty("messageId").GetString()}:result",
        moduleId = "employee-monitoring",
        organizationId = (string?)null,
        kind = "health",
        name = "employee-monitoring.health",
        timestamp = DateTimeOffset.UtcNow,
        idempotencyKey = (string?)null,
        payload = new { status = "ok" },
    };
}

static JsonElement HealthRequest() => JsonSerializer.SerializeToElement(new
{
    protocolVersion = 1,
    messageId = "health-check",
    moduleId = "employee-monitoring",
    organizationId = (string?)null,
    kind = "health",
    name = "employee-monitoring.health",
    timestamp = DateTimeOffset.UtcNow,
    idempotencyKey = (string?)null,
    payload = new { },
});

if (args.Contains("--self-test"))
{
    ModuleRuntimeTest.Run();
    var response = JsonSerializer.SerializeToElement(HandleEnvelope(HealthRequest()));
    if (response.GetProperty("moduleId").GetString() != "employee-monitoring" ||
        response.GetProperty("payload").GetProperty("status").GetString() != "ok")
    {
        throw new InvalidOperationException("runtime self-test failed");
    }
    Console.WriteLine(response.GetRawText());
    return;
}

if (args.Contains("--health"))
{
    Console.WriteLine(JsonSerializer.Serialize(HandleEnvelope(HealthRequest())));
    return;
}

string? line;
while ((line = Console.ReadLine()) is not null)
{
    if (string.IsNullOrWhiteSpace(line))
    {
        continue;
    }
    using var document = JsonDocument.Parse(line);
    Console.WriteLine(JsonSerializer.Serialize(HandleEnvelope(document.RootElement)));
}
