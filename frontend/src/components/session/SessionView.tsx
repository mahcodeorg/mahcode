import { SessionPane, type SessionPaneProps } from './SessionPane';

export type SessionViewProps = SessionPaneProps;
export type { SessionPaneProps };

export function SessionView(props: SessionViewProps) {
  return <SessionPane {...props} />;
}
