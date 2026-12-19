using Belf.Modules.EmployeeMonitoring.Services;

namespace Belf.Modules.EmployeeMonitoring.Adapters.Jobs;

public sealed class EmployeeMonitoringFlushActivityJob(EmployeeMonitoringFlushActivityJobService service)
{
    public Task<EmployeeMonitoringFlushActivityJobResult> RunAsync(string organizationId, CancellationToken cancellationToken = default) =>
        service.RunAsync(organizationId, cancellationToken);
}
