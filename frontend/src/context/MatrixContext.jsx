/* eslint-disable react-refresh/only-export-components */
import React, { createContext, useState, useContext } from 'react';
import * as sdk from 'matrix-js-sdk';
import { resolveApiUrl } from '../lib/localBase';

export const MatrixContext = createContext();

export const useMatrix = () => {
    const context = useContext(MatrixContext);
    if (!context) {
        throw new Error('useMatrix must be used within a MatrixProvider');
    }
    return context;
};

export const MatrixProvider = ({ children }) => {
    const [client, setClient] = useState(null);
    const [isSyncing, setIsSyncing] = useState(false);
    const [syncError, setSyncError] = useState(null);

    // Provide login functionality
    const login = async (baseUrl, userId, password) => {
        try {
            const tempClient = sdk.createClient({ baseUrl });
            const loginRes = await tempClient.login('m.login.password', {
                user: userId,
                password: password,
            });

            // Initialize the permanent client with access token
            const newClient = sdk.createClient({
                baseUrl,
                accessToken: loginRes.access_token,
                userId: loginRes.user_id,
            });

            await newClient.startClient({ initialSyncLimit: 10 });
            setClient(newClient);

            // Set up sync state listeners
            newClient.on('sync', (state, _prevState, res) => {
                if (state === 'PREPARED') {
                    setIsSyncing(true);
                    console.log("Matrix sync prepared");
                } else if (state === 'ERROR') {
                    setSyncError(new Error('Matrix sync error'));
                    console.error("Matrix sync error", res);
                }
            });

            return loginRes;
        } catch (err) {
            console.error('Matrix login failed:', err);
            throw err;
        }
    };

    const register = async (baseUrl, userId, password) => {
        try {
            const tempClient = sdk.createClient({ baseUrl });
            // Remove the '@' and ':domain' from userId if user typed it, matrix-js-sdk register takes localpart
            const localpart = userId.startsWith('@') ? userId.split(':')[0].substring(1) : userId;

            let registerRes;

            try {
                const sessionToken = typeof window !== 'undefined' ? window.localStorage.getItem('nexu_session_token') : null;
                const proxyRes = await fetch(resolveApiUrl('/api/matrix/register'), {
                    method: 'POST',
                    headers: {
                        'Content-Type': 'application/json',
                        ...(sessionToken ? { 'x-session-token': sessionToken } : {})
                    },
                    body: JSON.stringify({ baseUrl, username: localpart, password })
                });

                if (!proxyRes.ok) {
                    const errData = await proxyRes.json().catch(() => ({}));
                    throw new Error(errData.error || `Proxy Registration failed with status ${proxyRes.status}`);
                }
                registerRes = await proxyRes.json();
            } catch (proxyError) {
                console.warn('Backend proxy registration failed, falling back to direct Matrix registration...', proxyError);
                // Fallback attempt directly against the Homeserver just in case open registration is actually allowed
                registerRes = await tempClient.register(localpart, password, null, {
                    type: 'm.login.dummy'
                });
            }

            const newClient = sdk.createClient({
                baseUrl,
                accessToken: registerRes.access_token,
                userId: registerRes.user_id,
                deviceId: registerRes.device_id,
            });

            await newClient.startClient({ initialSyncLimit: 10 });
            setClient(newClient);

            newClient.on('sync', (state) => {
                if (state === 'PREPARED') {
                    setIsSyncing(true);
                } else if (state === 'ERROR') {
                    setSyncError(new Error('Matrix sync error'));
                }
            });

            return registerRes;
        } catch (err) {
            console.error('Matrix registration failed:', err);

            // Handle specific Homeserver restrictions
            if (err.httpStatus === 403 && err.message.includes('M_FORBIDDEN')) {
                throw new Error("Registration is disabled on this server. Please ask your admin to create your account or enable public registration.");
            }

            throw err;
        }
    };

    const logout = async () => {
        if (client) {
            try {
                await client.logout();
            } catch (err) {
                console.error("Logout error", err);
            }
            client.stopClient();
            setClient(null);
            setIsSyncing(false);
        }
    };

    const value = {
        client,
        isSyncing,
        syncError,
        login,
        register,
        logout,
    };

    return (
        <MatrixContext.Provider value={value}>
            {children}
        </MatrixContext.Provider>
    );
};
