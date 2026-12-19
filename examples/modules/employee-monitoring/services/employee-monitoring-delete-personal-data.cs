namespace Belf.Modules.EmployeeMonitoring.Services;

public sealed class EmployeeMonitoringDeletePersonalDataService
{
    public Task DeleteAsync(
        string employeeId,
        CancellationToken cancellationToken = default) => Task.CompletedTask;
}
