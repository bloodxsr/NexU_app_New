import { useMemo, useState } from 'react';
import { Navigate } from 'react-router-dom';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useAuth } from '../context/useAuth';
import { assignmentApi, scheduleApi } from '../lib/localBase';
import './Page.css';

const WEEK_DAYS = ['Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday'];
const toLocalDateKey = (dateLike = new Date()) => {
    const d = dateLike instanceof Date ? dateLike : new Date(dateLike);
    const y = d.getFullYear();
    const m = String(d.getMonth() + 1).padStart(2, '0');
    const day = String(d.getDate()).padStart(2, '0');
    return `${y}-${m}-${day}`;
};

export default function AssignmentsScheduling() {
    const { user, loading: authLoading, profileError, isTeacher } = useAuth();
    const queryClient = useQueryClient();

    const [taskTitle, setTaskTitle] = useState('');
    const [taskDesc, setTaskDesc] = useState('');
    const [taskDueDate, setTaskDueDate] = useState('');

    const [classTitle, setClassTitle] = useState('');
    const [classDay, setClassDay] = useState('Monday');
    const [classSlot, setClassSlot] = useState('09:00 - 10:00');
    const [classLocation, setClassLocation] = useState('Room 101');
    const [calendarMonth, setCalendarMonth] = useState(new Date());

    const assignmentsQuery = useQuery({
        queryKey: ['assignments', user?.id],
        enabled: !!user,
        queryFn: async () => assignmentApi.listByUser(user.id),
    });

    const scheduleQuery = useQuery({
        queryKey: ['schedule', user?.id],
        enabled: !!user,
        queryFn: async () => scheduleApi.listByUser(user.id),
    });

    const createAssignment = useMutation({
        mutationFn: async () => {
            await assignmentApi.create({
                user_id: user.id,
                title: taskTitle.trim(),
                description: taskDesc.trim(),
                due_date: taskDueDate,
            });
        },
        onSuccess: () => {
            setTaskTitle('');
            setTaskDesc('');
            setTaskDueDate('');
            queryClient.invalidateQueries({ queryKey: ['assignments', user?.id] });
        },
    });

    const toggleAssignment = useMutation({
        mutationFn: async ({ id, status }) => assignmentApi.updateStatus(id, status),
        onSuccess: () => {
            queryClient.invalidateQueries({ queryKey: ['assignments', user?.id] });
        },
    });

    const createSchedule = useMutation({
        mutationFn: async () => {
            await scheduleApi.create({
                user_id: user.id,
                title: classTitle.trim(),
                day: classDay,
                slot: classSlot.trim(),
                location: classLocation.trim(),
            });
        },
        onSuccess: () => {
            setClassTitle('');
            setClassSlot('09:00 - 10:00');
            setClassLocation('Room 101');
            queryClient.invalidateQueries({ queryKey: ['schedule', user?.id] });
        },
    });

    const removeSchedule = useMutation({
        mutationFn: async (id) => scheduleApi.remove(id),
        onSuccess: () => {
            queryClient.invalidateQueries({ queryKey: ['schedule', user?.id] });
        },
    });

    const assignmentsData = assignmentsQuery.data;
    const assignments = assignmentsData ?? [];
    const schedule = scheduleQuery.data ?? [];
    const deadlineMap = useMemo(() => {
        const map = new Map();
        (assignmentsData || []).forEach((item) => {
            if (!item.due_date) return;
            map.set(item.due_date, (map.get(item.due_date) || 0) + 1);
        });
        return map;
    }, [assignmentsData]);

    const calendarDays = useMemo(() => {
        const year = calendarMonth.getFullYear();
        const month = calendarMonth.getMonth();
        const firstDay = new Date(year, month, 1);
        const lastDay = new Date(year, month + 1, 0);
        const startPadding = firstDay.getDay();

        const cells = [];
        for (let i = 0; i < startPadding; i += 1) cells.push(null);
        for (let d = 1; d <= lastDay.getDate(); d += 1) {
            const date = new Date(year, month, d);
            const iso = toLocalDateKey(date);
            cells.push({ day: d, iso, count: deadlineMap.get(iso) || 0 });
        }
        return cells;
    }, [calendarMonth, deadlineMap]);

    if (authLoading) return <div className="page-container">Loading...</div>;
    if (!user) return <Navigate to="/login" />;
    if (profileError) return <div className="page-container">{profileError}</div>;

    return (
        <div className="page-container">
            <div className="page-content" style={{ maxWidth: '1100px' }}>
                <h1>Assignments & Scheduling</h1>
                <p style={{ color: 'var(--color-gray)', marginBottom: '2rem' }}>
                    Centralized coursework tracking, deadline reminders, and daily schedule management.
                </p>

                {isTeacher && (
                    <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(320px, 1fr))', gap: '1.2rem' }}>
                        <section className="tech-highlight">
                            <h2 style={{ marginTop: 0 }}>Add Assignment</h2>
                            <div className="form-group">
                                <label>Title</label>
                                <input value={taskTitle} onChange={(e) => setTaskTitle(e.target.value)} placeholder="e.g. Physics worksheet" />
                            </div>
                            <div className="form-group">
                                <label>Description</label>
                                <input value={taskDesc} onChange={(e) => setTaskDesc(e.target.value)} placeholder="Optional details" />
                            </div>
                            <div className="form-group">
                                <label>Due Date</label>
                                <input type="date" value={taskDueDate} onChange={(e) => setTaskDueDate(e.target.value)} />
                            </div>
                            <button
                                className="auth-submit"
                                onClick={() => createAssignment.mutate()}
                                disabled={!taskTitle.trim() || !taskDueDate || createAssignment.isPending}
                            >
                                {createAssignment.isPending ? 'Saving...' : 'Add Assignment'}
                            </button>
                        </section>

                        <section className="tech-highlight">
                            <h2 style={{ marginTop: 0 }}>Add Class Schedule</h2>
                            <div className="form-group">
                                <label>Class</label>
                                <input value={classTitle} onChange={(e) => setClassTitle(e.target.value)} placeholder="e.g. Chemistry Lab" />
                            </div>
                            <div className="form-group">
                                <label>Day</label>
                                <select value={classDay} onChange={(e) => setClassDay(e.target.value)}>
                                    {WEEK_DAYS.map((day) => <option key={day} value={day}>{day}</option>)}
                                </select>
                            </div>
                            <div className="form-group">
                                <label>Time Slot</label>
                                <input value={classSlot} onChange={(e) => setClassSlot(e.target.value)} placeholder="09:00 - 10:00" />
                            </div>
                            <div className="form-group">
                                <label>Location</label>
                                <input value={classLocation} onChange={(e) => setClassLocation(e.target.value)} placeholder="Room 101" />
                            </div>
                            <button
                                className="auth-submit"
                                onClick={() => createSchedule.mutate()}
                                disabled={!classTitle.trim() || !classSlot.trim() || !classLocation.trim() || createSchedule.isPending}
                            >
                                {createSchedule.isPending ? 'Saving...' : 'Add Schedule Slot'}
                            </button>
                        </section>
                    </div>
                )}

                <div style={{ marginTop: '1.2rem', display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(320px, 1fr))', gap: '1.2rem' }}>
                    <section className="tech-highlight">
                        <h2 style={{ marginTop: 0 }}>My Assignments</h2>
                        {assignmentsQuery.isLoading ? <p>Loading...</p> : assignments.length === 0 ? <p>No assignments yet.</p> : assignments.map((item) => (
                            <div key={item.id} style={{ borderBottom: '1px solid rgba(255,255,255,0.08)', padding: '0.7rem 0' }}>
                                <div style={{ display: 'flex', justifyContent: 'space-between', gap: '0.8rem' }}>
                                    <div>
                                        <div style={{ fontWeight: 700 }}>{item.title}</div>
                                        {item.description ? <div style={{ color: 'var(--color-gray)', fontSize: '0.9rem' }}>{item.description}</div> : null}
                                        <div style={{ color: 'var(--color-gray)', fontSize: '0.82rem' }}>Due: {item.due_date}</div>
                                    </div>
                                    <button
                                        className="card-nav-cta-button"
                                        style={{ height: '36px', background: item.status === 'done' ? '#4CAF50' : '#fff', color: '#000' }}
                                        disabled={!isTeacher}
                                        onClick={() => toggleAssignment.mutate({ id: item.id, status: item.status === 'done' ? 'pending' : 'done' })}
                                    >
                                        {!isTeacher ? 'View Only' : (item.status === 'done' ? 'Done' : 'Mark Done')}
                                    </button>
                                </div>
                            </div>
                        ))}
                    </section>

                    <section className="tech-highlight">
                        <h2 style={{ marginTop: 0 }}>My Weekly Schedule</h2>
                        {scheduleQuery.isLoading ? <p>Loading...</p> : schedule.length === 0 ? <p>No schedule entries yet.</p> : schedule.map((slot) => (
                            <div key={slot.id} style={{ borderBottom: '1px solid rgba(255,255,255,0.08)', padding: '0.7rem 0' }}>
                                <div style={{ display: 'flex', justifyContent: 'space-between', gap: '0.8rem' }}>
                                    <div>
                                        <div style={{ fontWeight: 700 }}>{slot.title}</div>
                                        <div style={{ color: 'var(--color-gray)', fontSize: '0.9rem' }}>{slot.day} • {slot.slot}</div>
                                        <div style={{ color: 'var(--color-gray)', fontSize: '0.82rem' }}>{slot.location}</div>
                                    </div>
                                    {isTeacher ? (
                                        <button className="card-nav-cta-button" style={{ height: '36px', background: '#ff6a41', color: '#fff' }} onClick={() => removeSchedule.mutate(slot.id)}>
                                            Remove
                                        </button>
                                    ) : null}
                                </div>
                            </div>
                        ))}
                    </section>
                </div>

                <section className="tech-highlight" style={{ marginTop: '1.2rem' }}>
                    <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: '0.8rem' }}>
                        <h2 style={{ margin: 0 }}>Deadline Calendar</h2>
                        <div style={{ display: 'flex', gap: '0.5rem' }}>
                            <button
                                className="card-nav-cta-button"
                                style={{ height: '36px', background: 'rgba(255,255,255,0.12)', color: '#fff' }}
                                onClick={() => setCalendarMonth(new Date(calendarMonth.getFullYear(), calendarMonth.getMonth() - 1, 1))}
                            >
                                Prev
                            </button>
                            <button
                                className="card-nav-cta-button"
                                style={{ height: '36px', background: 'rgba(255,255,255,0.12)', color: '#fff' }}
                                onClick={() => setCalendarMonth(new Date(calendarMonth.getFullYear(), calendarMonth.getMonth() + 1, 1))}
                            >
                                Next
                            </button>
                        </div>
                    </div>
                    <p style={{ color: 'var(--color-gray)', marginTop: 0 }}>
                        {calendarMonth.toLocaleString(undefined, { month: 'long', year: 'numeric' })}
                    </p>
                    <div style={{ display: 'grid', gridTemplateColumns: 'repeat(7, minmax(0, 1fr))', gap: '0.45rem' }}>
                        {['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat'].map((d) => (
                            <div key={d} style={{ color: 'var(--color-gray)', fontSize: '0.82rem', textTransform: 'uppercase' }}>{d}</div>
                        ))}
                        {calendarDays.map((cell, idx) => (
                            <div
                                key={`${cell?.iso || 'empty'}-${idx}`}
                                style={{
                                    minHeight: '68px',
                                    border: '1px solid rgba(255,255,255,0.08)',
                                    borderRadius: '10px',
                                    padding: '0.45rem',
                                    background: cell?.count ? 'rgba(255, 106, 65, 0.22)' : 'rgba(255,255,255,0.02)',
                                }}
                            >
                                {cell ? (
                                    <>
                                        <div style={{ fontWeight: 700, fontSize: '0.9rem' }}>{cell.day}</div>
                                        {cell.count > 0 ? (
                                            <div style={{ fontSize: '0.75rem', marginTop: '0.25rem' }}>
                                                {cell.count} deadline{cell.count > 1 ? 's' : ''}
                                            </div>
                                        ) : null}
                                    </>
                                ) : null}
                            </div>
                        ))}
                    </div>
                </section>
            </div>
        </div>
    );
}
