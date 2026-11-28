import { CopyButton } from './CopyButton';

interface CodeFrameProps {
  label: string;
  status?: string;
  code: string;
  copyLabel?: string;
}

export function CodeFrame({ label, status, code, copyLabel }: CodeFrameProps) {
  return (
    <div className="code-frame">
      <div className="code-frame__head">
        <div className="code-frame__meta">
          <span className="code-frame__label">{label}</span>
          {status ? <span className="code-frame__status">{status}</span> : null}
        </div>
        <CopyButton text={code} label={copyLabel ?? label} />
      </div>
      <pre className="code-frame__pre">
        <code>{code}</code>
      </pre>
    </div>
  );
}
