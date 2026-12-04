using System.Diagnostics;
using System.Text;
using System.Text.Json;

namespace CollectMetadata;

internal record Candidate(string provider, string id, string title, int? year)
{
    public string Label => string.Join(" · ", new[] { title, year?.ToString(), provider }.Where(s => s != null));
}
internal record LocalWork(string query, string[] source_files);
internal record Preview(LocalWork[] works, int files, int skipped);
internal record ServerWork(string id, string kind, string title);
internal record Library(string id, string name, ServerWork[] works);
internal record Export(string? directory, string? message);
internal record Outcome(string stage, string? message, Candidate[]? candidates, Export? output);

internal static class Engine
{
    public static async Task<T> Call<T>(object request)
    {
        var start = new ProcessStartInfo(Path.Combine(AppContext.BaseDirectory, "collect-metadata-engine.exe"))
        {
            UseShellExecute = false, CreateNoWindow = true, RedirectStandardInput = true,
            RedirectStandardOutput = true, StandardInputEncoding = new UTF8Encoding(false),
            StandardOutputEncoding = Encoding.UTF8
        };
        using var child = Process.Start(start) ?? throw new IOException("无法启动本地引擎。");
        Task<string> output = child.StandardOutput.ReadToEndAsync();
        await child.StandardInput.WriteAsync(JsonSerializer.Serialize(request));
        child.StandardInput.Close();
        await child.WaitForExitAsync();
        if (child.ExitCode != 0) throw new IOException("本地引擎已退出。");
        using var document = JsonDocument.Parse(await output);
        var reply = document.RootElement;
        if (reply.TryGetProperty("error", out var error)) throw new IOException(error.GetString());
        return reply.GetProperty("data").Deserialize<T>() ?? throw new IOException("服务尚未配置 Emby。");
    }
}
