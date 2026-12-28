using Belf.Sdk.Entitlements;
using System.Text.Json.Nodes;

static JsonNode Load(string name) =>
    JsonNode.Parse(File.ReadAllText($"../../../fixtures/security/v1/{name}.json"))!;
var v = Load("lease-vectors");
var l = Load("entitlement-lease");
var p = l["principal"]!;
var m = l["modules"]![0]!;
var context = new LeaseContext(v["kid"]!.ToString(), v["sec1"]!.ToString(), (ulong)v["now"]!,
    v["version"]!.ToString(), l["iss"]!.ToString(), l["aud"]!.ToString(), l["organizationId"]!.ToString(),
    l["deviceId"]!.ToString(), l["deviceKeyThumbprint"]!.ToString(),
    new Principal(p["kind"]!.ToString(), p["id"]!.ToString(), (ulong)p["assignmentVersion"]!),
    m["id"]!.ToString(), m["packageDigest"]!.ToString());
foreach (var item in v["cases"]!.AsArray())
{
    var result = EntitlementVerifier.Verify(item!["compact"]!.ToString(), context);
    if (result.Code != item["expected"]!.ToString() || (result.Claims != null) != (result.Code == "Ok") ||
        result.Claims != null && !result.Claims.Permissions.SequenceEqual(m["permissions"]!.AsArray().Select(x => x!.ToString())))
        throw new Exception($"Unexpected result {result.Code} for {item["id"]}");
    Console.WriteLine($"VECTOR {item["id"]}");
}
