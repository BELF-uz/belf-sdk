using Belf.Modules.EmployeeMonitoring.Contracts;
using Belf.Modules.EmployeeMonitoring.Services;

namespace Belf.Modules.EmployeeMonitoring.Adapters.Http;

public sealed record EmployeeMonitoringStartSessionRouteContext(string OrganizationId, string ActorId);

public interface IEmployeeMonitoringStartSessionRouteGuards
{
    Task<EmployeeMonitoringStartSessionRouteContext> OrganizationAsync(object request, CancellationToken cancellationToken);
    Task ModuleEnabledAsync(string organizationId, string moduleId, CancellationToken cancellationToken);
    Task PermissionAsync(string organizationId, string actorId, string permission, CancellationToken cancellationToken);
    Task<EmployeeMonitoringStartSessionInput> ContractAsync(object request, string contractName, CancellationToken cancellationToken);
}

public sealed class EmployeeMonitoringStartSessionRoute(EmployeeMonitoringStartSessionService service, IEmployeeMonitoringStartSessionRouteGuards guards)
{
    public async Task<EmployeeMonitoringStartSessionResult> InvokeAsync(object request, CancellationToken cancellationToken = default)
    {
        var context = await guards.OrganizationAsync(request, cancellationToken);
        await guards.ModuleEnabledAsync(context.OrganizationId, "employee-monitoring", cancellationToken);
        await guards.PermissionAsync(context.OrganizationId, context.ActorId, "employee-monitoring.start-session", cancellationToken);
        var validated = await guards.ContractAsync(request, "EmployeeMonitoringStartSessionInput", cancellationToken);
        var input = validated with { OrganizationId = context.OrganizationId };
        return await service.ExecuteAsync(input, cancellationToken);
    }
}
