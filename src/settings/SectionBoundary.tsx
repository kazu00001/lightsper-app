// One section failing must not take the window with it: the sidebar stays,
// the pane says what happened and offers to try again.

import { Component, type ErrorInfo, type ReactNode } from "react";

import { Button } from "../shared/ui";
import { Notice } from "./parts";

interface Props {
  children: ReactNode;
  /** Receives the error text for the app log. */
  onError?: (message: string) => void;
}

export class SectionBoundary extends Component<Props, { failed: boolean }> {
  state = { failed: false };

  static getDerivedStateFromError() {
    return { failed: true };
  }

  componentDidCatch(error: Error, info: ErrorInfo) {
    this.props.onError?.(`section render error: ${error?.stack ?? String(error)}\n${info.componentStack ?? ""}`);
  }

  render() {
    if (!this.state.failed) return this.props.children;
    return (
      <Notice
        tone="error"
        action={
          <Button size="s" onClick={() => this.setState({ failed: false })}>
            Reintentar
          </Button>
        }
      >
        <strong>Esta sección no se pudo mostrar.</strong> El resto de la app sigue funcionando. Si vuelve a pasar, cerrá esta ventana y abrila de nuevo.
      </Notice>
    );
  }
}
