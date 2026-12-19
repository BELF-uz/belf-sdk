using Belf.Modules.EmployeeMonitoring.Services;

namespace Belf.Modules.EmployeeMonitoring.Tests;

public static class EmployeeMonitoringIntegrationBoundary
{
    public static Type Service => typeof(EmployeeMonitoringService);
    public const string RequiredCapability = "employee-monitoring.system-events";
}
