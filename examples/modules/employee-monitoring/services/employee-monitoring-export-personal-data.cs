namespace Belf.Modules.EmployeeMonitoring.Services;

public sealed record EmployeeActivityExport(string EmployeeId, IReadOnlyList<string> ActivityIds);

public sealed class EmployeeMonitoringExportPersonalDataService
{
    public Task<EmployeeActivityExport> ExportAsync(
        string employeeId,
        CancellationToken cancellationToken = default) =>
        Task.FromResult(new EmployeeActivityExport(employeeId, Array.Empty<string>()));
}
