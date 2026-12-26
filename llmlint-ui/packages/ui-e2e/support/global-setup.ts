import { buildConsumer, removeConsumer } from "./consumer.ts";

/** Build the packed consumers once for the whole run. */
export default async function globalSetup(): Promise<() => void> {
  await buildConsumer();
  return removeConsumer;
}
