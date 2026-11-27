interface CodeFrameProps {
  label: string;
  status?: string;
  code: string;
}

export function CodeFrame({ label, status, code }: CodeFrameProps) {
  return (
    <div className="code-frame">
      <div className="code-frame__head">
        <span className="code-frame__label">{label}</span>
        {status ? <span className="code-frame__status">{status}</span> : null}
      </div>
      <pre className="code-frame__pre">
        <code>{code}</code>
      </pre>
    </div>
  );
}
