using Belf.Modules.EmployeeMonitoring.Contracts;

namespace Belf.Modules.EmployeeMonitoring.Services;

public sealed class EmployeeMonitoringStartSessionService
{
    public Task<EmployeeMonitoringStartSessionResult> ExecuteAsync(EmployeeMonitoringStartSessionInput input, CancellationToken cancellationToken = default)
    {
        cancellationToken.ThrowIfCancellationRequested();
        return Task.FromResult(new EmployeeMonitoringStartSessionResult(Array.Empty<string>()));
    }
}
