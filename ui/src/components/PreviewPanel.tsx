import { formatBytes } from "../format";
import type { PreviewResult } from "../types";

export default function PreviewPanel({ result }: { result: PreviewResult }) {
  return (
    <div className="preview">
      <div>
        <strong>{result.includedFiles.toLocaleString("en-US")}</strong> files included (
        {formatBytes(result.includedBytes)}) ·{" "}
        <strong>{result.ignoredFiles.toLocaleString("en-US")}</strong> ignored (
        {formatBytes(result.ignoredBytes)})
      </div>
      {result.topIgnored.length > 0 && (
        <table>
          <thead>
            <tr>
              <th>Largest ignored</th>
              <th>Files</th>
              <th>Size</th>
            </tr>
          </thead>
          <tbody>
            {result.topIgnored.map((f) => (
              <tr key={f.path}>
                <td className="mono">{f.path}</td>
                <td>{f.files.toLocaleString("en-US")}</td>
                <td>{formatBytes(f.bytes)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </div>
  );
}
