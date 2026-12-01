import { useCallback, useEffect, useRef, useState } from "react";
import { Loader2, RefreshCw, WifiOff } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardFooter, CardHeader } from "@/components/ui/card";
import { Separator } from "@/components/ui/separator";

const TARGET_URL = "https://erpplan.xyz/home";

declare global {
  interface Window {
    __TAURI__?: {
      core?: {
        invoke?: <T>(cmd: string) => Promise<T>;
      };
    };
  }
}

async function checkServerReachable(): Promise<boolean> {
  const invoke = window.__TAURI__?.core?.invoke;
  if (typeof invoke === "function") {
    try {
      return await invoke<boolean>("check_connection");
    } catch {
      return false;
    }
  }
  return navigator.onLine;
}

export function App() {
  const [status, setStatus] = useState<"checking" | "offline">("checking");
  const [isRetrying, setIsRetrying] = useState(false);
  const inFlightRef = useRef(false);
  const timerRef = useRef<number | null>(null);

  const attemptConnect = useCallback(async (manual: boolean) => {
    if (inFlightRef.current) return;
    inFlightRef.current = true;

    if (timerRef.current !== null) {
      window.clearTimeout(timerRef.current);
      timerRef.current = null;
    }

    if (manual) {
      setIsRetrying(true);
    }

    const ok = await checkServerReachable();
    inFlightRef.current = false;
    setIsRetrying(false);

    if (ok) {
      window.location.replace(TARGET_URL);
      return;
    }

    setStatus("offline");
    timerRef.current = window.setTimeout(() => {
      void attemptConnect(false);
    }, 8000);
  }, []);

  useEffect(() => {
    void attemptConnect(false);

    const handleOnline = () => {
      void attemptConnect(false);
    };

    window.addEventListener("online", handleOnline);
    return () => {
      window.removeEventListener("online", handleOnline);
      if (timerRef.current !== null) {
        window.clearTimeout(timerRef.current);
      }
    };
  }, [attemptConnect]);

  return (
    <main className="min-h-screen w-full flex items-center justify-center p-4 bg-background bg-[radial-gradient(circle_at_50%_0%,rgba(11,45,38,0.04)_0%,transparent_60%)]">
      <div className="w-full max-w-[420px]">
        <Card className="p-6 sm:p-8 items-center text-center shadow-[0_8px_30px_-12px_rgba(11,45,38,0.12)]">
          <CardHeader className="p-0 items-center gap-4">
            <div className="flex items-center gap-2">
              <span
                className="w-8 h-8 rounded-lg bg-background border border-border flex items-center justify-center shrink-0"
                aria-hidden="true"
              >
                <svg width="20" height="20" viewBox="0 0 512 512" fill="none">
                  <path
                    d="M 160.0 378.9 A 156 156 0 0 1 256.0 100.0 C 280.0 100.0 320.0 160.0 320.0 256.0 A 64 64 0 0 1 192.0 256.0 C 192.0 160.0 412.0 100.0 412.0 256.0 A 156 156 0 0 1 352.0 378.9"
                    stroke="#0B2D26"
                    strokeWidth="48"
                    strokeLinecap="round"
                    strokeLinejoin="round"
                  />
                </svg>
              </span>
              <span className="text-sm font-semibold tracking-tight text-foreground">
                Madar
              </span>
            </div>

            <div
              className="w-16 h-16 rounded-full bg-muted border border-border flex items-center justify-center text-primary"
              aria-hidden="true"
            >
              {status === "checking" ? (
                <Loader2 className="w-6 h-6 animate-spin" />
              ) : (
                <WifiOff className="w-6 h-6 stroke-[1.8]" />
              )}
            </div>

            <Badge variant="secondary">
              <span
                className={
                  status === "checking"
                    ? "w-2 h-2 rounded-full bg-primary animate-pulse"
                    : "w-2 h-2 rounded-full bg-zinc-400"
                }
              />
              <span>
                {status === "checking" ? "Checking connection" : "Offline"}
              </span>
            </Badge>
          </CardHeader>

          <CardContent className="p-0 flex flex-col items-center gap-2" aria-live="polite">
            <h1 className="text-xl font-semibold tracking-tight text-foreground">
              {status === "checking"
                ? "Connecting to server..."
                : "No internet connection"}
            </h1>
            <p className="text-sm leading-relaxed text-muted-foreground max-w-[320px]">
              {status === "checking"
                ? "Please wait a moment while we prepare your workspace."
                : "Unable to reach the Madar server right now. Check your network connection and try again."}
            </p>
          </CardContent>

          {status === "offline" && (
            <CardFooter className="p-0 w-full flex-col gap-4">
              <Separator />
              <Button
                type="button"
                className="w-full"
                disabled={isRetrying}
                onClick={() => void attemptConnect(true)}
              >
                <RefreshCw
                  className={isRetrying ? "w-4 h-4 animate-spin" : "w-4 h-4"}
                />
                <span>{isRetrying ? "Checking..." : "Try again"}</span>
              </Button>
              <p className="text-xs text-muted-foreground">
                Will automatically reconnect once you are back online.
              </p>
            </CardFooter>
          )}
        </Card>
      </div>
    </main>
  );
}

export default App;
