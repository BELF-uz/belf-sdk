namespace Belf.Modules.EmployeeMonitoring.Services;

public interface IEmployeeMonitoringPolicyUpdatedProcessedEventStore
{
    Task<bool> ClaimAsync(string idempotencyKey, CancellationToken cancellationToken);
}

public sealed record EmployeeMonitoringPolicyUpdatedHandlerResult(bool Duplicate, string EntityId);

public sealed class EmployeeMonitoringPolicyUpdatedHandlerService(IEmployeeMonitoringPolicyUpdatedProcessedEventStore store)
{
    public async Task<EmployeeMonitoringPolicyUpdatedHandlerResult> HandleAsync(string idempotencyKey, string entityId, CancellationToken cancellationToken = default)
    {
        if (!await store.ClaimAsync(idempotencyKey, cancellationToken))
        {
            return new EmployeeMonitoringPolicyUpdatedHandlerResult(true, entityId);
        }

        return new EmployeeMonitoringPolicyUpdatedHandlerResult(false, entityId);
    }
}
