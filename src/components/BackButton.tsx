/**
 * The Back button beside a page's heading: it returns to the page the
 * person was on before this one, at the place they left it.
 */
import { component$, $ } from "@builder.io/qwik";
import { useNavigate } from "@builder.io/qwik-city";
import { LuArrowLeft } from "@qwikest/icons/lucide";
import LiquidMetalButton from "./LiquidMetalButton";
import { backTarget } from "../utils/backStack";

export const BackButton = component$(() => {
  const nav = useNavigate();
  const back = $(async () => {
    await nav(backTarget());
  });
  return (
    <LiquidMetalButton onClick$={back} class="p-2 shrink-0" title="Back" testId="page-back">
      <LuArrowLeft class="w-5 h-5" />
    </LiquidMetalButton>
  );
});
