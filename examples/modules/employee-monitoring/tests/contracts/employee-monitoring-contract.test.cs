using Belf.Modules.EmployeeMonitoring.Contracts;

namespace Belf.Modules.EmployeeMonitoring.Tests;

public static class EmployeeMonitoringContractBoundary
{
    public static Type CommandInput => typeof(StartSessionInput);
    public static Type EventPayload => typeof(ActivityRecordedPayload);
}
