namespace Belf.Modules.EmployeeMonitoring.Services;

public sealed record EmployeeMonitoringFlushActivityJobResult(string ModuleId, string OrganizationId);

public sealed class EmployeeMonitoringFlushActivityJobService
{
    public Task<EmployeeMonitoringFlushActivityJobResult> RunAsync(string organizationId, CancellationToken cancellationToken = default) =>
        Task.FromResult(new EmployeeMonitoringFlushActivityJobResult("employee-monitoring", organizationId));
}
