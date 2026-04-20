import { useEffect, useState } from 'react';
import { useAuth } from '../context/useAuth';
import { Navigate } from 'react-router-dom';
import { profileApi } from '../lib/localBase';
import './Page.css';
import './AdminDashboard.css';

export default function AdminDashboard() {
    const { user, isAdmin, loading: authLoading } = useAuth();
    const [profiles, setProfiles] = useState([]);
    const [loading, setLoading] = useState(true);
    const [error, setError] = useState('');
    const [rfidInputs, setRfidInputs] = useState({});
    const [linking, setLinking] = useState({});

    const fetchProfiles = async () => {
        try {
            const data = await profileApi.listAll();
            setProfiles(data);
        } catch (err) {
            setError(err.message || 'Failed to fetch profiles');
        } finally {
            setLoading(false);
        }
    };

    useEffect(() => {
        if (!authLoading && isAdmin) {
            fetchProfiles();
        }
    }, [authLoading, isAdmin]);

    if (authLoading || loading) return <div className="page-container admin-portal-page"><div className="page-content">Loading...</div></div>;
    if (!user) return <Navigate to="/login" />;
    if (!isAdmin) return <Navigate to="/dashboard" />;

    const students = profiles.filter(p => p.role === 'student');
    const teachers = profiles.filter(p => p.role === 'teacher');

    const handleRfidChange = (id, value) => {
        setRfidInputs(prev => ({ ...prev, [id]: value }));
    };

    const handleLinkRfid = async (teacherId) => {
        const uid = rfidInputs[teacherId];
        if (!uid) return;
        
        setLinking(prev => ({ ...prev, [teacherId]: true }));
        try {
            await profileApi.linkRfid(teacherId, uid);
            // Update local state without refetching everything
            setProfiles(prev => prev.map(p => p.id === teacherId ? { ...p, rfid_uid: uid } : p));
            setRfidInputs(prev => ({ ...prev, [teacherId]: '' }));
        } catch (err) {
            alert(`Failed to link RFID: ${err.message}`);
        } finally {
            setLinking(prev => ({ ...prev, [teacherId]: false }));
        }
    };

    return (
        <div className="page-container admin-portal-page">
            <div className="page-content">
                <div className="admin-header">
                    <p className="module-kicker">Administrator Portal</p>
                    <h1>Directory Management</h1>
                    <p className="module-subtext" style={{ marginTop: '0.5rem' }}>
                        View registered users and manage hardware integrations.
                    </p>
                    {error && <div className="auth-error" style={{ marginTop: '1rem' }}>{error}</div>}
                </div>

                <div className="admin-tables-container">
                    
                    <section className="admin-table-section">
                        <h2>Registered Faculty ({teachers.length})</h2>
                        <table className="admin-table">
                            <thead>
                                <tr>
                                    <th>Name/ID</th>
                                    <th>Email</th>
                                    <th>RFID Linkage Status</th>
                                    <th>Payout / Degrees</th>
                                    <th>Resume</th>
                                    <th>Actions</th>
                                </tr>
                            </thead>
                            <tbody>
                                {teachers.map(teacher => (
                                    <tr key={teacher.id}>
                                        <td>{teacher.username || teacher.id.substring(0, 8)}
                                            <div className="hover-info">
                                                <p><strong>ID:</strong> {teacher.id}</p>
                                                <p><strong>Role:</strong> {teacher.role}</p>
                                                <p><strong>Linked RFID:</strong> {teacher.rfid_uid || 'None'}</p>
                                                {teacher.payout_details && <p><strong>Payout:</strong> {teacher.payout_details}</p>}
                                                {teacher.degrees && <p><strong>Degrees:</strong> {teacher.degrees}</p>}
                                            </div>
                                        </td>
                                        <td>{teacher.email}</td>
                                        <td style={{ color: teacher.rfid_uid ? '#4CAF50' : 'var(--color-gray)' }}>{teacher.rfid_uid ? `Linked: ${teacher.rfid_uid}` : 'Unlinked'}</td>
                                        <td>{teacher.payout_details || teacher.degrees ? '' : ''}</td>
                                        <td>{teacher.resume_url ? <a href={teacher.resume_url} target="_blank" rel="noopener noreferrer">View Resume</a> : ''}</td>
                                        <td>
                                            {!teacher.rfid_uid && (
                                                <div className="rfid-admin-form">
                                                    <input 
                                                        type="text" 
                                                        placeholder="Enter UID..."
                                                        value={rfidInputs[teacher.id] || ''}
                                                        onChange={e => handleRfidChange(teacher.id, e.target.value)}
                                                    />
                                                    <button 
                                                        onClick={() => handleLinkRfid(teacher.id)}
                                                        disabled={linking[teacher.id] || !rfidInputs[teacher.id]}
                                                    >
                                                        {linking[teacher.id] ? 'Linking...' : 'Link'}
                                                    </button>
                                                </div>
                                            )}
                                            {teacher.rfid_uid && (
                                                <div className="rfid-admin-form">
                                                    <input 
                                                        type="text" 
                                                        placeholder="Override UID..."
                                                        value={rfidInputs[teacher.id] || ''}
                                                        onChange={e => handleRfidChange(teacher.id, e.target.value)}
                                                    />
                                                    <button 
                                                        onClick={() => handleLinkRfid(teacher.id)}
                                                        disabled={linking[teacher.id] || !rfidInputs[teacher.id]}
                                                    >
                                                        {linking[teacher.id] ? 'Updating...' : 'Update'}
                                                    </button>
                                                </div>
                                            )}
                                        </td>
                                    </tr>
                                ))}
                                {teachers.length === 0 && (
                                    <tr><td colSpan="4" style={{textAlign: 'center', padding: '2rem'}}>No faculty registered</td></tr>
                                )}
                            </tbody>
                        </table>
                    </section>

                    <section className="admin-table-section">
                        <h2>Registered Students ({students.length})</h2>
                        <table className="admin-table">
                            <thead>
                                <tr>
                                    <th>Name/ID</th>
                                    <th>Email</th>
                                    <th>Academic Info</th>
                                    <th>Attendance %</th>
                                </tr>
                            </thead>
                            <tbody>
                                {students.map(student => (
                                    <tr key={student.id}>
                                        <td>
                                            <div className="hover-target">
                                                {student.username || student.id.substring(0, 8)}
                                                <div className="hover-info">
                                                    <p><strong>ID:</strong> {student.id}</p>
                                                    <p><strong>Branch:</strong> {student.field_of_study || 'N/A'}</p>
                                                    <p><strong>Sem/Sec:</strong> {student.semester || 'N/A'} / {student.section || 'N/A'}</p>
                                                </div>
                                            </div>
                                        </td>
                                        <td>{student.email}</td>
                                        <td>{student.field_of_study} - Sem {student.semester} - Sec {student.section}</td>
                                        <td style={{ color: (student.attendance_percentage !== undefined && student.attendance_percentage < 75) ? 'red' : '' }}>
                                            {student.attendance_percentage !== undefined ? `${student.attendance_percentage.toFixed(1)}%` : 'N/A'}
                                        </td>
                                    </tr>
                                ))}
                                {students.length === 0 && (
                                    <tr><td colSpan="3" style={{textAlign: 'center', padding: '2rem'}}>No students registered</td></tr>
                                )}
                            </tbody>
                        </table>
                    </section>

                </div>
            </div>
        </div>
    );
}
