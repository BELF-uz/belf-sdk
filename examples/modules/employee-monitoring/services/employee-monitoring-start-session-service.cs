namespace Belf.Modules.EmployeeMonitoring.Services;

public sealed class EmployeeMonitoringStartSessionService
{
    public object Execute(string organizationId, string actorId) => new { ModuleId = "employee-monitoring", OrganizationId = organizationId };
}
