import * as React from "react";
import { cva, type VariantProps } from "class-variance-authority";
import { cn } from "@/lib/utils";

const buttonVariants = cva(
  "inline-flex items-center justify-center gap-2 whitespace-nowrap rounded-lg text-sm font-medium transition-[background-color,opacity,transform] duration-150 ease-[cubic-bezier(0.23,1,0.32,1)] active:scale-[0.98] disabled:pointer-events-none disabled:opacity-60 outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 cursor-pointer",
  {
    variants: {
      variant: {
        default: "bg-primary text-primary-foreground shadow-xs hover:bg-primary/90",
        glow: "relative overflow-hidden bg-primary text-primary-foreground rounded-[12px] h-[45px] px-4 shadow-[0_4px_30px_rgba(0,0,0,0.18)] [@media(hover:hover)_and_(pointer:fine)]:hover:-translate-y-px before:content-[''] before:pointer-events-none before:absolute before:-left-1 before:-top-11 before:w-[153px] before:h-[99px] before:bg-[radial-gradient(circle,rgba(212,175,124,0.45)_0%,transparent_70%)] before:z-0 [&>*]:relative [&>*]:z-10",
        outline: "border border-border bg-card shadow-xs hover:bg-secondary",
        ghost: "hover:bg-secondary",
      },
      size: {
        default: "h-10 px-4 py-2",
        sm: "h-8 rounded-md px-3 text-xs",
        lg: "h-11 rounded-lg px-6",
      },
    },
    defaultVariants: {
      variant: "default",
      size: "default",
    },
  }
);

function Button({
  className,
  variant,
  size,
  ...props
}: React.ComponentProps<"button"> & VariantProps<typeof buttonVariants>) {
  return (
    <button
      data-slot="button"
      className={cn(buttonVariants({ variant, size, className }))}
      {...props}
    />
  );
}

export { Button, buttonVariants };
