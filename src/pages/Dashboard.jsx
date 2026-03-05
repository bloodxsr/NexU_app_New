import { useEffect } from 'react';
import { useAuth } from '../context/useAuth';
import { Link, useNavigate } from 'react-router-dom';
import SpotlightCard from '../components/SpotlightCard';
import './Page.css';

function FeatureCard({ title, desc, to, spotlightColor }) {
    return (
        <Link to={to} className="feature-card-link">
            <SpotlightCard className="feature-card" spotlightColor={spotlightColor}>
                <p className="feature-card-kicker">Module</p>
                <h3>{title}</h3>
                <p>{desc}</p>
                <span className="feature-card-cta">Open module</span>
            </SpotlightCard>
        </Link>
    );
}

export default function Dashboard() {
    const { user, profile, loading, isTeacher } = useAuth();
    const navigate = useNavigate();
    const displayName = profile?.username || user?.username || (profile?.email || user?.email || 'User').split('@')[0];

    useEffect(() => {
        if (!loading && !user) {
            navigate('/login');
        }
    }, [user, loading, navigate]);

    if (loading) return <div className="page-container dashboard-page dashboard-loading-wrap">
        <div className="dashboard-loading">
            <h2>Loading your Nexu workspace...</h2>
            <p>Preparing your modules.</p>
        </div>
    </div>;

    if (!user) return null;

    return (
        <div className="page-container dashboard-page">
            <div className="page-content dashboard-content">
                <section className="dashboard-hero">
                    <div className="dashboard-hero-main">
                        <p className="dashboard-kicker">Nexu Workspace</p>
                        <h1 className="dashboard-title">Dashboard</h1>
                        <h2 className="dashboard-name">{displayName}</h2>
                        <p className="dashboard-email">{profile?.email || user.email}</p>
                        <div className="dashboard-action-row">
                            <Link className="dashboard-action primary" to={isTeacher ? '/teacher/upload' : '/resources'}>
                                {isTeacher ? 'Upload Resources' : 'View Resources'}
                            </Link>
                            <Link className="dashboard-action ghost" to="/matrix">
                                Open Matrix
                            </Link>
                        </div>
                    </div>

                    <div className="dashboard-hero-side">
                        <div className="dashboard-meta-block">
                            <p>Role</p>
                            <strong>{profile?.role}</strong>
                        </div>
                        {profile?.role === 'student' && (
                            <div className="dashboard-meta-block">
                                <p>Branch</p>
                                <strong>{profile?.field_of_study}</strong>
                            </div>
                        )}
                        {profile?.role === 'student' && (
                            <div className="dashboard-meta-block">
                                <p>Semester / Section</p>
                                <strong>{profile?.semester} / {profile?.section}</strong>
                            </div>
                        )}
                        <div className="dashboard-meta-block">
                            <p>Status</p>
                            <strong>Active</strong>
                        </div>
                    </div>
                </section>

                <section className="dashboard-modules-head">
                    <p className="dashboard-kicker">Core Modules</p>
                    <h2>Everything you need, one click away.</h2>
                </section>

                <div className="dashboard-modules-grid">
                    <FeatureCard
                        title="Real-Time Attendance"
                        desc={isTeacher ? 'Mark subject-wise attendance and track student status.' : 'Track your attendance percentage subject-wise.'}
                        to="/attendance"
                        spotlightColor="rgba(255, 170, 0, 0.23)"
                    />
                    <FeatureCard
                        title="Exams & Resources"
                        desc={isTeacher ? 'Upload notes/assignments for each branch.' : 'Access branch-wise notes, assignments, and exam resources.'}
                        to={isTeacher ? '/teacher/upload' : '/resources'}
                        spotlightColor="rgba(0, 229, 255, 0.22)"
                    />
                    <FeatureCard
                        title="Matrix Protocol"
                        desc="Official communication channels for announcements, faculty desk, and project groups."
                        to="/matrix"
                        spotlightColor="rgba(255, 0, 132, 0.2)"
                    />
                </div>
            </div>
        </div>
    );
}
