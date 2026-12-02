import { useCallback, useEffect, useRef, useState } from "react";
import { AnimatePresence, motion, useReducedMotion } from "motion/react";
import { RefreshCw, WifiOff, X } from "lucide-react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardFooter, CardHeader } from "@/components/ui/card";
import { Separator } from "@/components/ui/separator";

const TARGET_URL = "https://erpplan.xyz/home";
const MIN_SPLASH_MS = 900;
const EASE_OUT = [0.23, 1, 0.32, 1] as const;
const LOGO_PATH =
  "M 160.0 378.9 A 156 156 0 0 1 256.0 100.0 C 280.0 100.0 320.0 160.0 320.0 256.0 A 64 64 0 0 1 192.0 256.0 C 192.0 160.0 412.0 100.0 412.0 256.0 A 156 156 0 0 1 352.0 378.9";

declare global {
  interface Window {
    __TAURI__?: {
      core?: {
        invoke?: <T>(cmd: string) => Promise<T>;
      };
    };
  }
}

function MadarLogoSvg({
  size,
  animated = false,
  reducedMotion = false,
}: {
  size: number;
  animated?: boolean;
  reducedMotion?: boolean;
}) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 512 512"
      fill="none"
      shapeRendering="geometricPrecision"
    >
      {animated && !reducedMotion ? (
        <motion.path
          d={LOGO_PATH}
          stroke="#0B2D26"
          strokeWidth="48"
          strokeLinecap="round"
          strokeLinejoin="round"
          initial={{ pathLength: 0, opacity: 0 }}
          animate={{ pathLength: 1, opacity: 1 }}
          transition={{ duration: 0.5, ease: EASE_OUT }}
        />
      ) : (
        <path
          d={LOGO_PATH}
          stroke="#0B2D26"
          strokeWidth="48"
          strokeLinecap="round"
          strokeLinejoin="round"
        />
      )}
    </svg>
  );
}

async function closeSplashWindow(): Promise<void> {
  const invoke = window.__TAURI__?.core?.invoke;
  if (typeof invoke === "function") {
    await invoke("close_splash");
  }
}

async function enterMainApp(): Promise<void> {
  const invoke = window.__TAURI__?.core?.invoke;
  if (typeof invoke === "function") {
    await invoke("enter_app");
    return;
  }
  window.location.replace(TARGET_URL);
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
  const [status, setStatus] = useState<"splash" | "offline">("splash");
  const [isRetrying, setIsRetrying] = useState(false);
  const shouldReduceMotion = Boolean(useReducedMotion());
  const inFlightRef = useRef(false);
  const timerRef = useRef<number | null>(null);
  const mountTimeRef = useRef<number>(Date.now());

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

    if (ok) {
      const elapsed = Date.now() - mountTimeRef.current;
      const remaining = Math.max(0, MIN_SPLASH_MS - elapsed);
      window.setTimeout(() => {
        void enterMainApp();
      }, remaining);
      return;
    }

    inFlightRef.current = false;
    setIsRetrying(false);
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
    <main className="min-h-screen w-full flex items-center justify-center p-4 bg-background bg-[radial-gradient(circle_at_50%_45%,rgba(11,45,38,0.05)_0%,transparent_60%)] overflow-hidden">
      <AnimatePresence mode="wait">
        {status === "splash" ? (
          <motion.div
            key="splash"
            initial={shouldReduceMotion ? { opacity: 0 } : { opacity: 0, scale: 0.94 }}
            animate={shouldReduceMotion ? { opacity: 1 } : { opacity: 1, scale: 1 }}
            exit={shouldReduceMotion ? { opacity: 0 } : { opacity: 0, scale: 0.96 }}
            transition={
              shouldReduceMotion
                ? { duration: 0.2, ease: EASE_OUT }
                : { type: "spring", duration: 0.45, bounce: 0.15 }
            }
            className="flex flex-col items-center gap-4 select-none"
            aria-label="Loading Madar Erp"
          >
            <div className="w-24 h-24 rounded-[24px] bg-card border border-border shadow-[0_14px_34px_-12px_rgba(11,45,38,0.16)] flex items-center justify-center">
              <MadarLogoSvg size={58} animated reducedMotion={shouldReduceMotion} />
            </div>

            <motion.span
              initial={shouldReduceMotion ? { opacity: 0 } : { opacity: 0, y: 6 }}
              animate={shouldReduceMotion ? { opacity: 1 } : { opacity: 1, y: 0 }}
              transition={{ delay: 0.06, duration: 0.24, ease: EASE_OUT }}
              className="text-base font-semibold tracking-tight text-foreground"
            >
              Madar Erp
            </motion.span>
          </motion.div>
        ) : (
          <motion.div
            key="offline"
            initial={shouldReduceMotion ? { opacity: 0 } : { opacity: 0, scale: 0.96, y: 8 }}
            animate={shouldReduceMotion ? { opacity: 1 } : { opacity: 1, scale: 1, y: 0 }}
            exit={{ opacity: 0 }}
            transition={{ duration: 0.24, ease: EASE_OUT }}
            className="w-full max-w-[420px]"
          >
            <Card className="relative p-6 sm:p-8 items-center text-center shadow-[0_8px_30px_-12px_rgba(11,45,38,0.12)]">
              <button
                type="button"
                aria-label="Close"
                onClick={() => void closeSplashWindow()}
                className="absolute top-3 right-3 w-8 h-8 rounded-md flex items-center justify-center text-muted-foreground hover:text-foreground hover:bg-muted transition-[background-color,color] duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] cursor-pointer"
              >
                <X className="w-4 h-4" />
              </button>
              <CardHeader className="p-0 items-center gap-4">
                <div className="flex items-center gap-2">
                  <span
                    className="w-8 h-8 rounded-lg bg-background border border-border flex items-center justify-center shrink-0"
                    aria-hidden="true"
                  >
                    <MadarLogoSvg size={20} />
                  </span>
                  <span className="text-sm font-semibold tracking-tight text-foreground">
                    Madar
                  </span>
                </div>

                <div
                  className="w-16 h-16 rounded-full bg-muted border border-border flex items-center justify-center text-primary"
                  aria-hidden="true"
                >
                  <WifiOff className="w-6 h-6 stroke-[1.8]" />
                </div>

                <Badge variant="secondary">
                  <span className="w-2 h-2 rounded-full bg-zinc-400" />
                  <span>Offline</span>
                </Badge>
              </CardHeader>

              <CardContent
                className="p-0 flex flex-col items-center gap-2"
                aria-live="polite"
              >
                <h1 className="text-xl font-semibold tracking-tight text-foreground">
                  No internet connection
                </h1>
                <p className="text-sm leading-relaxed text-muted-foreground max-w-[320px]">
                  Unable to reach the Madar server right now. Check your network
                  connection and try again.
                </p>
              </CardContent>

              <CardFooter className="p-0 w-full flex-col gap-4">
                <Separator />
                <Button
                  type="button"
                  variant="glow"
                  className="w-full justify-between px-3"
                  disabled={isRetrying}
                  onClick={() => void attemptConnect(true)}
                >
                  <span className="flex-1 text-center font-medium">
                    {isRetrying ? "Checking..." : "Try again"}
                  </span>
                  <span className="w-[29px] h-[29px] rounded-[6px] bg-primary-foreground text-primary inline-flex items-center justify-center shrink-0">
                    <RefreshCw
                      className={isRetrying ? "w-4 h-4 animate-spin" : "w-4 h-4"}
                    />
                  </span>
                </Button>
                <p className="text-xs text-muted-foreground">
                  Will automatically reconnect once you are back online.
                </p>
              </CardFooter>
            </Card>
          </motion.div>
        )}
      </AnimatePresence>
    </main>
  );
}

export default App;
