using Belf.Modules.EmployeeMonitoring.Services;

namespace Belf.Modules.EmployeeMonitoring.Tests;

public static class EmployeeMonitoringEventBoundary
{
    public static Type Publisher => typeof(EmployeeMonitoringActivityRecordedPublisher);
    public static Type IdempotentHandler => typeof(EmployeeMonitoringPolicyUpdatedHandlerService);
}
