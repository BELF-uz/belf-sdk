namespace Belf.Modules.EmployeeMonitoring.Services;

public sealed class EmployeeMonitoringService
{
    public const string ModuleId = "employee-monitoring";

    public object Describe(string organizationId) => new
    {
        ModuleId,
        OrganizationId = organizationId,
    };
}
