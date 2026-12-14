// Capture remains available through the shared controller. Recall must enter
// one native transaction before effects; the legacy incremental path can adopt
// settings after the native looper has refused its synchronous load.
import {createTransactionalSetups} from '../record/setup.js';
import type {SetupHost,Setups} from '../record/setup.js';

export function createDesktopSetups(host: SetupHost): Setups {
    return createTransactionalSetups(host, {
        async apply() {
            throw new Error('Native setup recall is not connected yet. Your current setup is unchanged.');
        },
    });
}
