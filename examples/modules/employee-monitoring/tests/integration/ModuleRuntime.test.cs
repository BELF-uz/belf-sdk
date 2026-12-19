using Belf.Modules.EmployeeMonitoring.Services;

namespace Belf.Modules.EmployeeMonitoring.Tests;

public static class ModuleRuntimeTest
{
    public static void Run()
    {
        if (EmployeeMonitoringService.ModuleId != "employee-monitoring")
        {
            throw new InvalidOperationException("module identity self-test failed");
        }
    }
}
