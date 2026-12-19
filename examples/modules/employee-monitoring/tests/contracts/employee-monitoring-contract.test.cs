using Belf.Modules.EmployeeMonitoring.Contracts;

namespace Belf.Modules.EmployeeMonitoring.Tests;

public static class EmployeeMonitoringContractBoundary
{
    public static Type CommandInput => typeof(EmployeeMonitoringStartSessionInput);
    public static Type EventPayload => typeof(ActivityRecordedPayload);
}
