import { Component, type ReactNode } from "react";
import { t } from "@app/i18n";
import { reportPageCrash } from "./application-errors";
import { ErrorBanner } from "@app/components/ui";
import styles from "./page-error.module.scss";

/**
 * One page failing to render shows its error here instead of blanking the
 * whole window; the other pages keep working.
 */
export class PageErrorBoundary extends Component<
  { name: string; children: ReactNode },
  { error?: Error }
> {
  state: { error?: Error } = {};
  static getDerivedStateFromError(error: Error) {
    return { error };
  }
  componentDidCatch(error: Error, info: { componentStack?: string | null }) {
    console.error(
      `[${this.props.name}] page crashed`,
      error,
      info.componentStack,
    );
    if (import.meta.env.ISCT_DEV_BUILD)
      reportPageCrash(this.props.name, error, info.componentStack);
  }
  render() {
    const { error } = this.state;
    if (!error) return this.props.children;
    return (
      <ErrorBanner
        className={styles.pageError}
        w="100%"
        data-title-row
        title={error.message}
        onRetry={() => this.setState({ error: undefined })}
      >
        {t("app.thisPageHitAnError")}
      </ErrorBanner>
    );
  }
}
