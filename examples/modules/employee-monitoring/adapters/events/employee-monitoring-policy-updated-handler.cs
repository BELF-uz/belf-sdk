using Belf.Modules.EmployeeMonitoring.Services;

namespace Belf.Modules.EmployeeMonitoring.Adapters.Events;

public sealed class EmployeeMonitoringPolicyUpdatedHandler(EmployeeMonitoringPolicyUpdatedHandlerService service)
{
    public Task<EmployeeMonitoringPolicyUpdatedHandlerResult> HandleAsync(string idempotencyKey, string entityId, CancellationToken cancellationToken = default) =>
        service.HandleAsync(idempotencyKey, entityId, cancellationToken);
}
