import { useState } from 'react';
import { useNavigate } from 'react-router-dom';
import { Eye, EyeOff } from 'lucide-react';
import { useAuth } from '../context/useAuth';
import ScrollCanvas from '../components/ScrollCanvas';
import './Auth.css';

export default function Auth() {
    const [isLogin, setIsLogin] = useState(true);
    const [identifier, setIdentifier] = useState('');
    const [username, setUsername] = useState('');
    const [email, setEmail] = useState('');
    const [password, setPassword] = useState('');
    const [showPassword, setShowPassword] = useState(false);
    const [role, setRole] = useState('student');
    const [fieldOfStudy, setFieldOfStudy] = useState('AIML');
    const [semester, setSemester] = useState('1');
    const [section, setSection] = useState('A');
    const [error, setError] = useState('');
    const [loading, setLoading] = useState(false);

    const { signIn, signUp } = useAuth();
    const navigate = useNavigate();

    const handleSubmit = async (e) => {
        e.preventDefault();
        setError('');
        setLoading(true);

        try {
            let authResult;
            if (isLogin) {
                authResult = await signIn(identifier, password);
            } else {
                authResult = await signUp(
                    email,
                    username,
                    password,
                    role,
                    role === 'student' ? fieldOfStudy : null,
                    role === 'student' ? semester : null,
                    role === 'student' ? section : null,
                );
            }

            if (authResult?.session) {
                navigate('/dashboard');
            } else {
                setError('Account created. Please verify your email, then log in.');
            }
        } catch (err) {
            setError(err.message || 'An error occurred during authentication');
        } finally {
            setLoading(false);
        }
    };

    return (
        <div className="auth-page">
            <div style={{ position: 'absolute', top: 0, left: 0, width: '100vw', height: '100vh', zIndex: 0 }}>
                <ScrollCanvas />
            </div>
            <div className="auth-container">
                <div className="auth-card">
                    <div className="auth-header">
                        <h1>{isLogin ? 'Welcome Back' : 'Join Nexu'}</h1>
                        <p>{isLogin ? 'Login to your account' : 'Create your student or teacher profile'}</p>
                    </div>

                    <form onSubmit={handleSubmit} className="auth-form">
                        {isLogin ? (
                            <div className="form-group">
                                <label>Username or Email</label>
                                <input
                                    type="text"
                                    value={identifier}
                                    onChange={(e) => setIdentifier(e.target.value)}
                                    required
                                    placeholder="username or name@example.com"
                                />
                            </div>
                        ) : (
                            <>
                                <div className="form-group">
                                    <label>Username</label>
                                    <input
                                        type="text"
                                        value={username}
                                        onChange={(e) => setUsername(e.target.value)}
                                        required
                                        placeholder="your_username"
                                    />
                                </div>

                                <div className="form-group">
                                    <label>Email Address</label>
                                    <input
                                        type="email"
                                        value={email}
                                        onChange={(e) => setEmail(e.target.value)}
                                        required
                                        placeholder="name@example.com"
                                    />
                                </div>
                            </>
                        )}

                        <div className="form-group">
                            <label>Password</label>
                            <div className="password-field">
                                <input
                                    type={showPassword ? 'text' : 'password'}
                                    value={password}
                                    onChange={(e) => setPassword(e.target.value)}
                                    required
                                    placeholder="........"
                                />
                                <button
                                    type="button"
                                    className="password-toggle"
                                    onClick={() => setShowPassword((prev) => !prev)}
                                    aria-label={showPassword ? 'Hide password' : 'Show password'}
                                >
                                    {showPassword ? <EyeOff size={18} /> : <Eye size={18} />}
                                </button>
                            </div>
                        </div>

                        {!isLogin && (
                            <>
                                <div className="form-group">
                                    <label>I am a...</label>
                                    <div className="role-selector">
                                        <button
                                            type="button"
                                            className={role === 'student' ? 'active' : ''}
                                            onClick={() => setRole('student')}
                                        >
                                            Student
                                        </button>
                                        <button
                                            type="button"
                                            className={role === 'teacher' ? 'active' : ''}
                                            onClick={() => setRole('teacher')}
                                        >
                                            Teacher
                                        </button>
                                    </div>
                                </div>

                                {role === 'student' && (
                                    <>
                                        <div className="form-group">
                                            <label>Field of Study</label>
                                            <select
                                                value={fieldOfStudy}
                                                onChange={(e) => setFieldOfStudy(e.target.value)}
                                            >
                                                <option value="AIML">BTech AIML</option>
                                                <option value="IIOT">BTech IIOT</option>
                                                <option value="CSE">BTech CSE</option>
                                            </select>
                                        </div>

                                        <div className="form-group">
                                            <label>Semester</label>
                                            <select
                                                value={semester}
                                                onChange={(e) => setSemester(e.target.value)}
                                            >
                                                <option value="1">Semester 1</option>
                                                <option value="2">Semester 2</option>
                                                <option value="3">Semester 3</option>
                                                <option value="4">Semester 4</option>
                                                <option value="5">Semester 5</option>
                                                <option value="6">Semester 6</option>
                                                <option value="7">Semester 7</option>
                                                <option value="8">Semester 8</option>
                                            </select>
                                        </div>

                                        <div className="form-group">
                                            <label>Section</label>
                                            <select
                                                value={section}
                                                onChange={(e) => setSection(e.target.value)}
                                            >
                                                <option value="A">Section A</option>
                                                <option value="B">Section B</option>
                                                <option value="C">Section C</option>
                                            </select>
                                        </div>
                                    </>
                                )}
                            </>
                        )}

                        {error && <div className="auth-error">{error}</div>}

                        <button type="submit" className="auth-submit" disabled={loading}>
                            {loading ? 'Processing...' : (isLogin ? 'Sign In' : 'Create Account')}
                        </button>
                    </form>

                    <div className="auth-footer">
                        <button onClick={() => setIsLogin(!isLogin)} className="toggle-auth">
                            {isLogin ? "Don't have an account? Sign Up" : 'Already have an account? Login'}
                        </button>
                    </div>
                </div>
            </div>
        </div>
    );
}
