import { useCallback, useEffect, useState, type MouseEvent } from "react";
import { ArrowLeft, Copy, Minus, RefreshCw, Square, X } from "lucide-react";

const LOGO_PATH =
  "M 160.0 378.9 A 156 156 0 0 1 256.0 100.0 C 280.0 100.0 320.0 160.0 320.0 256.0 A 64 64 0 0 1 192.0 256.0 C 192.0 160.0 412.0 100.0 412.0 256.0 A 156 156 0 0 1 352.0 378.9";

declare global {
  interface Window {
    __madarSetTitle?: (title: string) => void;
    __madarSetLoading?: (loading: boolean) => void;
    __madarSetMaximized?: (maximized: boolean) => void;
  }
}

async function invokeTauri<T = void>(cmd: string): Promise<T | undefined> {
  const invoke = window.__TAURI__?.core?.invoke;
  if (typeof invoke !== "function") return undefined;
  try {
    return await invoke<T>(cmd);
  } catch {
    return undefined;
  }
}

export function Titlebar() {
  const [pageTitle, setPageTitle] = useState("Madar");
  const [isLoading, setIsLoading] = useState(false);
  const [isMaximized, setIsMaximized] = useState(false);

  useEffect(() => {
    window.__madarSetTitle = (nextTitle: string) => {
      const cleaned = typeof nextTitle === "string" ? nextTitle.trim() : "";
      setPageTitle(cleaned || "Madar");
    };
    window.__madarSetLoading = (loading: boolean) => {
      setIsLoading(Boolean(loading));
    };
    window.__madarSetMaximized = (maximized: boolean) => {
      setIsMaximized(Boolean(maximized));
    };

    void invokeTauri<string>("titlebar_get_title").then((initialTitle) => {
      if (typeof initialTitle === "string" && initialTitle.trim().length > 0) {
        setPageTitle(initialTitle.trim());
      }
    });
    void invokeTauri<boolean>("titlebar_is_maximized").then((maximized) => {
      if (typeof maximized === "boolean") {
        setIsMaximized(maximized);
      }
    });

    return () => {
      delete window.__madarSetTitle;
      delete window.__madarSetLoading;
      delete window.__madarSetMaximized;
    };
  }, []);

  const handleBack = useCallback(() => {
    void invokeTauri("titlebar_go_back");
  }, []);

  const handleRefresh = useCallback(() => {
    setIsLoading(true);
    void invokeTauri("titlebar_reload");
  }, []);

  const handleMinimize = useCallback(() => {
    void invokeTauri("titlebar_minimize");
  }, []);

  const handleClose = useCallback(() => {
    void invokeTauri("titlebar_close");
  }, []);

  const handleDragMouseDown = useCallback(
    (e: MouseEvent<HTMLElement>) => {
      if (e.button !== 0 || e.detail > 1) return;
      void invokeTauri("titlebar_start_dragging");
    },
    []
  );

  const handleToggleMaximize = useCallback(() => {
    void invokeTauri("titlebar_toggle_maximize");
  }, []);

  const stopPropagation = useCallback((e: MouseEvent<HTMLButtonElement>) => {
    e.stopPropagation();
  }, []);

  const iconBtnClass =
    "w-8 h-8 rounded-md inline-flex items-center justify-center text-muted-foreground hover:text-foreground hover:bg-muted active:bg-secondary transition-colors duration-150 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring cursor-pointer shrink-0";

  return (
    <header
      dir="ltr"
      onMouseDown={handleDragMouseDown}
      onDoubleClick={handleToggleMaximize}
      className="h-10 w-full bg-background border-b border-border flex items-center justify-between px-2 gap-2 select-none overflow-hidden"
    >
      {/* Left: Navigation controls (Back & Refresh) */}
      <nav
        aria-label="Page navigation"
        className="flex items-center gap-1 shrink-0"
      >
        <button
          type="button"
          aria-label="Back"
          title="Back"
          onMouseDown={stopPropagation}
          onDoubleClick={stopPropagation}
          onClick={handleBack}
          className={iconBtnClass}
        >
          <ArrowLeft className="w-4 h-4 stroke-[1.9]" />
        </button>
        <button
          type="button"
          aria-label="Refresh"
          title="Refresh"
          onMouseDown={stopPropagation}
          onDoubleClick={stopPropagation}
          onClick={handleRefresh}
          className={iconBtnClass}
        >
          <RefreshCw
            className={
              isLoading
                ? "w-4 h-4 stroke-[1.9] animate-spin text-primary"
                : "w-4 h-4 stroke-[1.9]"
            }
          />
        </button>
      </nav>

      {/* Center: Active page title */}
      <div className="flex-1 min-w-0 h-full flex items-center justify-center gap-2 px-2 cursor-default">
        <svg
          width={16}
          height={16}
          viewBox="0 0 512 512"
          fill="none"
          aria-hidden="true"
          className="hidden sm:block shrink-0"
        >
          <path
            d={LOGO_PATH}
            stroke="currentColor"
            className="text-primary"
            strokeWidth="52"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
        </svg>
        <h1
          title={pageTitle}
          className="text-xs sm:text-sm font-medium tracking-tight text-foreground truncate"
        >
          {pageTitle}
        </h1>
      </div>

      {/* Right: Window controls (Minimize, Maximize/Restore & Close) */}
      <div
        role="group"
        aria-label="Window controls"
        className="flex items-center gap-1 shrink-0"
      >
        <button
          type="button"
          aria-label="Minimize"
          title="Minimize"
          onMouseDown={stopPropagation}
          onDoubleClick={stopPropagation}
          onClick={handleMinimize}
          className={iconBtnClass}
        >
          <Minus className="w-4 h-4 stroke-[1.9]" />
        </button>
        <button
          type="button"
          aria-label={isMaximized ? "Restore" : "Maximize"}
          title={isMaximized ? "Restore" : "Maximize"}
          onMouseDown={stopPropagation}
          onDoubleClick={stopPropagation}
          onClick={handleToggleMaximize}
          className={iconBtnClass}
        >
          {isMaximized ? (
            <Copy className="w-3.5 h-3.5 stroke-[1.9] -scale-x-100" />
          ) : (
            <Square className="w-3.5 h-3.5 stroke-[1.9]" />
          )}
        </button>
        <button
          type="button"
          aria-label="Close"
          title="Close"
          onMouseDown={stopPropagation}
          onDoubleClick={stopPropagation}
          onClick={handleClose}
          className="w-8 h-8 rounded-md inline-flex items-center justify-center text-muted-foreground hover:text-red-700 hover:bg-red-500/15 active:bg-red-500/25 transition-colors duration-150 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring cursor-pointer shrink-0"
        >
          <X className="w-4 h-4 stroke-[1.9]" />
        </button>
      </div>
    </header>
  );
}

export default Titlebar;
