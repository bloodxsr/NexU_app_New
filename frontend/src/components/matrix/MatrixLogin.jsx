import React, { useState } from 'react';
import SpotlightCard from '../SpotlightCard';
import './MatrixProtocol.css';

export default function MatrixLogin({ onLogin, onRegister }) {
    const [isRegisterMode, setIsRegisterMode] = useState(false);
    const [baseUrl, setBaseUrl] = useState('https://matrix.org');
    const [userId, setUserId] = useState('');
    const [password, setPassword] = useState('');
    const [isLoading, setIsLoading] = useState(false);
    const [error, setError] = useState('');

    const handleSubmit = async (e) => {
        e.preventDefault();
        setIsLoading(true);
        setError('');

        try {
            if (isRegisterMode) {
                await onRegister(baseUrl, userId, password);
            } else {
                await onLogin(baseUrl, userId, password);
            }
        } catch (err) {
            setError(err.message || `Failed to ${isRegisterMode ? 'register' : 'login'} to Matrix server`);
        } finally {
            setIsLoading(false);
        }
    };

    return (
        <div className="matrix-login-container">
            <SpotlightCard className="matrix-login-box" spotlightColor="rgba(0, 229, 255, 0.22)">
                <div className="matrix-login-header">
                    <h2>{isRegisterMode ? 'Create Matrix Account' : 'Connect to Matrix Server'}</h2>
                    <p>{isRegisterMode ? 'Register a new account on your college node' : "Enter your college's Matrix server details"}</p>
                </div>

                {error && <div className="matrix-error-message login-error">{error}</div>}

                <form onSubmit={handleSubmit} className="matrix-login-form">
                    <div className="matrix-form-group">
                        <label>Homeserver URL</label>
                        <input
                            type="text"
                            value={baseUrl}
                            onChange={(e) => setBaseUrl(e.target.value)}
                            placeholder="https://matrix.yourcollege.edu"
                            required
                        />
                    </div>
                    <div className="matrix-form-group">
                        <label>{isRegisterMode ? 'Choose Username (Localpart)' : 'Username / Matrix ID'}</label>
                        <input
                            type="text"
                            value={userId}
                            onChange={(e) => setUserId(e.target.value)}
                            placeholder={isRegisterMode ? 'student123' : '@student:yourcollege.edu'}
                            required
                        />
                    </div>
                    <div className="matrix-form-group">
                        <label>Password</label>
                        <input
                            type="password"
                            value={password}
                            onChange={(e) => setPassword(e.target.value)}
                            placeholder={isRegisterMode ? 'Choose a strong password' : 'Enter your password'}
                            required
                            minLength={isRegisterMode ? 8 : 1}
                        />
                    </div>

                    <button type="submit" className="matrix-submit-btn" disabled={isLoading}>
                        {isLoading ? 'Connecting...' : (isRegisterMode ? 'Create Account' : 'Connect to Matrix')}
                    </button>

                    <div className="matrix-login-toggle">
                        <span onClick={() => setIsRegisterMode(!isRegisterMode)}>
                            {isRegisterMode ? 'Already have an account? Sign In.' : "Don't have an account? Register."}
                        </span>
                    </div>
                </form>
            </SpotlightCard>
        </div>
    );
}
